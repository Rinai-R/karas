import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { TriggerEngine } from './trigger-engine'
import { initialCheckpoint } from './trigger-scheduler'

const plugin = 'example.forge'
const templateId = `${plugin}:watch`
const watch = { id: 'watch', source: 'forge', description: 'Watch', eventTypes: ['change'] }

function profile() {
  const dir = mkdtempSync(join(tmpdir(), 'trigger-recovery-'))
  const open = () => new TriggerEngine({ dbPath: join(dir, 'journal.sqlite') }, () => [])
  let engine = open()
  return {
    engine,
    restart() {
      engine.close()
      engine = open()
      return engine
    },
    close() {
      engine.close()
      rmSync(dir, { recursive: true, force: true })
    }
  }
}

it('rejects PR watches on plugin loops at creation and edit', async () => {
  const engine = new TriggerEngine({}, () => [])
  try {
    engine.registerPlugin(plugin, '1', [
      { ...watch, mode: 'loop', intervalMs: 60000, maxRounds: 12, budgetMs: 3600000 }
    ])
    const patch = { repository: 'acme/service', prNumber: 24, enabled: true }
    await expect(engine.manage({ op: 'create', templateId, patch })).rejects.toThrow('builtin:loop')
    const { createdId } = await engine.manage({ op: 'create', templateId, patch: {} })
    for (const edit of [patch, { repository: patch.repository }, { prNumber: 24 }]) {
      await expect(engine.manage({ op: 'configure', id: createdId!, patch: edit })).rejects.toThrow(
        'builtin:loop'
      )
    }
    expect(engine.checkpoint(createdId!)?.config.enabled).toBe(false)
    await engine.manage({
      op: 'create',
      templateId: 'builtin:loop',
      patch: { ...patch, enabled: false }
    })
  } finally {
    engine.close()
  }
})

it('persists a disabled invalid upgrade before repair and restores replacement fields on restart', async () => {
  const db = profile()
  const schema = (key: string) => [
    { ...watch, configFields: [{ key, label: 'Project', type: 'repo' as const, required: true }] }
  ]
  try {
    let engine = db.engine
    engine.registerPlugin(plugin, '1', schema('repo'))
    const { createdId } = await engine.manage({
      op: 'create',
      templateId,
      patch: { enabled: true, pluginConfig: { repo: 'acme/service' } }
    })
    const id = createdId!
    engine = db.restart()
    engine.registerPlugin(plugin, '2', schema('project'))
    await engine.manage({ op: 'list' })
    expect(engine.checkpoint(id)?.config.enabled).toBe(false)
    expect((await engine.getHost().journal.call('checkpoints')).get(id)?.config.enabled).toBe(false)
    await engine.manage({ op: 'configure', id, patch: { pluginConfig: { project: 'acme/new' } } })
    engine = db.restart()
    engine.registerPlugin(plugin, '2', schema('project'))
    await engine.manage({ op: 'list' })
    expect(engine.checkpoint(id)?.config).toMatchObject({
      enabled: false,
      pluginConfig: { project: 'acme/new' }
    })
    expect(engine.checkpoint(id)?.config.pluginConfig).not.toHaveProperty('repo')
  } finally {
    db.close()
  }
})

it('limits available sources while retaining legacy checkpoints through registration and restart', async () => {
  const db = profile()
  try {
    const saved = { ...initialCheckpoint(watch, { enabled: true }, 0), cursor: 'resume' }
    for (let i = 0; i < 28; i++) {
      await db.engine.getHost().journal.call('save', `forge${i}/watch`, saved)
    }
    let engine = db.restart()
    const create = () => engine.manage({ op: 'create', templateId: 'builtin:schedule', patch: {} })
    const { sources } = await engine.manage({ op: 'list' })
    expect(sources.filter((s) => s.health === 'plugin unavailable')).toHaveLength(28)
    const first = await create()
    expect(first.sources).toHaveLength(33)
    for (let i = 1; i < 28; i++) {
      await create()
    }
    const checkFull = async () => {
      await expect(create()).rejects.toThrow('Trigger source limit (32) exceeded')
      const rows = (await engine.manage({ op: 'list' })).sources
      expect(rows.filter((s) => s.health !== 'plugin unavailable')).toHaveLength(32)
      expect(rows.find((s) => s.id === 'forge0/watch')).toMatchObject({
        health: 'plugin unavailable',
        enabled: false,
        cursor: 'resume',
        removable: true
      })
    }
    engine.registerPlugin('forge0', '1', [watch])
    await checkFull()
    engine = db.restart()
    engine.registerPlugin('forge0', '1', [watch])
    await checkFull()
    const after = await engine.manage({ op: 'delete', id: first.createdId! })
    expect(after.sources.find((s) => s.id === 'forge0/watch')).toMatchObject({
      health: 'disabled',
      enabled: false,
      cursor: 'resume'
    })
    await expect(create()).rejects.toThrow('Trigger source limit (32) exceeded')
  } finally {
    db.close()
  }
})

it('exposes 28 missing legacy rows, frees capacity and never revives a missing subscription', async () => {
  const db = profile()
  try {
    const state = { ...initialCheckpoint(watch, { enabled: true }, 0), cursor: 'resume' }
    for (let i = 0; i < 28; i++) {
      await db.engine.getHost().journal.call('save', `forge${i}/watch`, state)
    }
    let engine = db.restart()
    engine.registerPlugin('forge0', '1', [watch])
    const { sources } = await engine.manage({ op: 'list' })
    expect(sources).toHaveLength(32)
    expect(sources.find((s) => s.id === 'forge0/watch')).toMatchObject({
      enabled: true,
      cursor: 'resume'
    })
    expect(sources.find((s) => s.id === 'forge1/watch')).toMatchObject({
      enabled: false,
      removable: true,
      templateId: 'forge1:watch'
    })
    for (const source of sources.filter((s) => s.id.startsWith('builtin:'))) {
      await expect(engine.manage({ op: 'delete', id: source.id })).rejects.toThrow('built-in')
    }
    await engine.manage({ op: 'delete', id: 'forge1/watch' })
    await engine.manage({ op: 'create', templateId: 'builtin:schedule', patch: {} })
    engine.registerPlugin('forge2', '1', [watch])
    expect(engine.checkpoint('forge2/watch')?.config.enabled).toBe(false)
    engine = db.restart()
    engine.registerPlugin('forge2', '1', [watch])
    await engine.manage({ op: 'list' })
    expect(engine.checkpoint('forge2/watch')).toMatchObject({
      config: { enabled: false },
      cursor: 'resume'
    })
    expect(engine.checkpoint('forge1/watch')).toBeUndefined()
  } finally {
    db.close()
  }
})
