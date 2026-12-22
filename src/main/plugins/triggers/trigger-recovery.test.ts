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

it.each([
  ['fresh', 'alpha', 'beta'],
  ['fresh', 'beta', 'alpha'],
  ['legacy', 'alpha', 'beta'],
  ['legacy', 'beta', 'alpha'],
  ['paused', 'alpha', 'beta']
])('keeps the incumbent at capacity (%s, %s before %s)', async (kind, first, second) => {
  const db = profile()
  let engine = db.engine
  const register = (name: string) => engine.registerPlugin(name, '1', [watch])
  const create = async (templateId: string, enabled = false) =>
    (await engine.manage({ op: 'create', templateId, patch: { enabled } })).createdId!
  const enabled = kind !== 'paused'
  try {
    let alpha = 'alpha/watch'
    let beta = 'beta/watch'
    if (kind === 'legacy') {
      for (const id of [alpha, beta]) {
        const state = initialCheckpoint(watch, { enabled: id === beta }, 0)
        await engine.getHost().journal.call('save', id, { ...state, cursor: id })
      }
      engine = db.restart()
      register('beta')
    } else {
      const uninstall = register('alpha')
      alpha = await create('alpha:watch')
      uninstall()
    }
    const schedule = await create('builtin:schedule')
    for (let i = 1; i < 27; i++) {
      await create('builtin:schedule')
    }
    if (kind !== 'legacy') {
      register('beta')
      beta = await create('beta:watch', enabled)
    }
    register('alpha')
    const check = async (waiting: boolean) => {
      const { sources } = await engine.manage({ op: 'list' })
      const saved = await engine.getHost().journal.call('checkpoints')
      expect.soft(saved.get(beta)?.config.enabled).toBe(enabled)
      expect
        .soft(sources.find((s) => s.id === beta))
        .toMatchObject({ enabled, health: enabled ? 'shadow' : 'disabled' })
      expect
        .soft(sources.find((s) => s.id === alpha))
        .toMatchObject({ enabled: false, health: waiting ? 'plugin unavailable' : 'disabled' })
      expect(sources.filter((s) => s.health !== 'plugin unavailable')).toHaveLength(32)
      if (kind === 'legacy') {
        expect(engine.checkpoint(beta)?.cursor).toBe(beta)
        expect(engine.checkpoint(alpha)?.cursor).toBe(alpha)
      }
    }
    await check(true)
    engine = db.restart()
    register(first)
    await engine.getHost().journal.call('checkpoints')
    register(second)
    engine.setPluginDiscovery(Promise.resolve())
    await check(true)
    await engine.manage({ op: 'delete', id: schedule })
    await check(false)
  } finally {
    db.close()
  }
})

it('protects paused admissions even when an earlier legacy ID returns first', async () => {
  const db = profile()
  try {
    const state = initialCheckpoint(watch, { enabled: false }, 0)
    const journal = db.engine.getHost().journal
    for (const id of ['alpha/watch', 'beta/watch']) {
      await journal.call('save', id, state)
    }
    let engine = db.restart()
    const removeAlpha = engine.registerPlugin('alpha', '1', [watch])
    engine.registerPlugin('beta', '1', [watch])
    await engine.manage({ op: 'list' })
    removeAlpha()
    for (let i = 0; i < 27; i++) {
      await engine.manage({ op: 'create', templateId: 'builtin:schedule', patch: {} })
    }
    engine.registerPlugin('alpha', '1', [watch])
    engine = db.restart()
    engine.registerPlugin('alpha', '1', [watch])
    engine.registerPlugin('beta', '1', [watch])
    engine.setPluginDiscovery(Promise.resolve())
    const { sources } = await engine.manage({ op: 'list' })
    expect(sources.find((s) => s.id === 'beta/watch')?.health).toBe('disabled')
    expect(sources.find((s) => s.id === 'alpha/watch')?.health).toBe('plugin unavailable')
  } finally {
    db.close()
  }
})

it('keeps all schedules when an older profile has no admission markers', async () => {
  const db = profile()
  try {
    for (let i = 0; i < 28; i++) {
      await db.engine.manage({ op: 'create', templateId: 'builtin:schedule', patch: {} })
    }
    await db.engine
      .getHost()
      .journal.call('save', 'alpha/watch', initialCheckpoint(watch, { enabled: true }, 0))
    const engine = db.restart()
    engine.registerPlugin('alpha', '1', [watch])
    engine.setPluginDiscovery(Promise.resolve())
    const { sources } = await engine.manage({ op: 'list' })
    expect(sources.filter((s) => s.mode === 'schedule')).toHaveLength(29)
    expect(sources.find((s) => s.id === 'alpha/watch')?.health).toBe('plugin unavailable')
    expect(engine.checkpoint('alpha/watch')?.config.enabled).toBe(true)
  } finally {
    db.close()
  }
})

it('preserves enabled legacy overflow until a slot opens and keeps the promotion on restart', async () => {
  const db = profile()
  try {
    const state = initialCheckpoint(watch, { enabled: true }, 0)
    const names = Array.from({ length: 30 }, (_, index) => `forge${index}`)
    for (const name of names) {
      await db.engine
        .getHost()
        .journal.call(
          'save',
          `${name}/watch`,
          name === 'forge0' ? initialCheckpoint(watch, { enabled: false }, 0) : state
        )
    }
    let engine = db.restart()
    const discover = async () => {
      for (const name of names) {
        engine.registerPlugin(name, '1', [watch])
      }
      engine.setPluginDiscovery(Promise.resolve())
      return (await engine.manage({ op: 'list' })).sources
    }
    const rows = await discover()
    expect(rows.find((s) => s.id === 'forge0/watch')?.health).toBe('plugin unavailable')
    const waiting = rows.find((s) => s.health === 'plugin unavailable' && s.id !== 'forge0/watch')!
    const active = rows.filter((s) => s.enabled)
    expect(active).toHaveLength(28)
    const disk = await engine.getHost().journal.call('checkpoints')
    expect(disk.get(waiting.id)?.config.enabled).toBe(true)
    expect(disk.get(waiting.id)?.deferred).toBe(true)
    const freed = await engine.manage({ op: 'delete', id: active[0].id })
    expect(freed.sources.find((s) => s.id === waiting.id)?.enabled).toBe(true)
    const promoted = await engine.getHost().journal.call('checkpoints')
    expect(promoted.get(waiting.id)?.deferred).toBeUndefined()
    engine = db.restart()
    expect((await discover()).find((s) => s.id === waiting.id)?.enabled).toBe(true)
  } finally {
    db.close()
  }
})

it('revokes a waiting subscription when its plugin is actually removed', async () => {
  const db = profile()
  try {
    const state = initialCheckpoint(watch, { enabled: true }, 0)
    for (let i = 0; i < 29; i++) {
      await db.engine.getHost().journal.call('save', `forge${i}/watch`, state)
    }
    const engine = db.restart()
    const unload = new Map<string, () => void>()
    for (let i = 0; i < 29; i++) {
      unload.set(`forge${i}`, engine.registerPlugin(`forge${i}`, '1', [watch]))
    }
    engine.setPluginDiscovery(Promise.resolve())
    const { sources } = await engine.manage({ op: 'list' })
    const waiting = sources.find((s) => s.health === 'plugin unavailable')!
    unload.get(waiting.pluginId!)!()
    const disk = await engine.getHost().journal.call('checkpoints')
    expect(disk.get(waiting.id)?.config.enabled).toBe(false)
    engine.registerPlugin(waiting.pluginId!, '1', [watch])
    unload.get(sources.find((s) => s.enabled)!.pluginId!)!()
    expect(
      (await engine.manage({ op: 'list' })).sources.find((s) => s.id === waiting.id)?.health
    ).toBe('disabled')
  } finally {
    db.close()
  }
})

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
