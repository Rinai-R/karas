import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, expect, it, vi } from 'vitest'
import type { PluginTriggerContribution } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import { TriggerEngine, type PluginTriggerDriver } from './trigger-engine'

const bots = () => [
  { id: 'review', name: 'Review' },
  { id: 'watch', name: 'Watch' }
]
const pluginId = 'example.forge'
const templateId = `${pluginId}:changes`
const changes: PluginTriggerContribution = {
  id: 'changes',
  source: 'forge',
  description: 'Repository activity',
  title: 'Forge',
  eventTypes: ['push'],
  configFields: [
    { key: 'project', type: 'repo', label: 'Project', required: true },
    { key: 'drafts', type: 'boolean', label: 'Drafts', defaultValue: false }
  ]
}
const event = {
  source: 'builtin:schedule',
  eventType: 'push',
  convKey: 'branch',
  dedupeKey: 'same',
  trusted: true,
  payload: {}
}

afterEach(() => {
  vi.useRealTimers()
})

it('keeps names, bindings, dedupe keys and pending deliveries independent across deletion and restart', async () => {
  vi.useFakeTimers({ now: 100000 })
  const dir = mkdtempSync(join(tmpdir(), 'trigger-instances-'))
  const deliveries: unknown[] = []
  const open = () =>
    new TriggerEngine(
      {
        dbPath: join(dir, 'profile.sqlite'),
        onDispatch: (first, batch) => {
          deliveries.push([first.source, batch.policy.target, batch.events.length])
        }
      },
      bots
    )
  const schedule = 'builtin:schedule'
  let engine = open()
  try {
    engine.start()
    const create = async (botId: string) =>
      (
        await engine.manage({
          op: 'create',
          templateId: schedule,
          patch: { botId, enabled: true, intervalMs: 60000, debounceMs: 1000 }
        })
      ).createdId!
    const first = await create('review')
    const second = await create('watch')
    for (const id of [first, second]) {
      const response = await engine.manage({ op: 'test', id, key: 'same', dryRun: false })
      expect(response.result).toBe('2 accepted · 1 duplicate')
    }
    await engine.manage({ op: 'configure', id: second, patch: { name: 'Watch service' } })
    await expect(engine.manage({ op: 'delete', id: schedule })).rejects.toThrow('built-in')
    await engine.manage({ op: 'delete', id: first })
    engine.close()
    engine = open()
    engine.start()
    const restored = await engine.manage({ op: 'test', id: second, key: 'same', dryRun: false })
    expect(restored.result).toBe('0 accepted · 3 duplicate')
    expect(restored.sources.find(({ id }) => id === second)).toMatchObject({
      name: 'Watch service',
      templateId: schedule,
      enabled: true,
      removable: true,
      config: { botId: 'watch', intervalMs: 60000, cron: null }
    })
    expect(restored.sources.find(({ id }) => id === schedule)).toMatchObject({
      enabled: false,
      removable: false
    })
    expect(restored.sources.some(({ id }) => id === first)).toBe(false)
    expect(restored.history.some(({ source }) => source === first)).toBe(false)
    vi.setSystemTime(Date.now() + 1001)
    await engine.getHost().flush()
    expect(deliveries).toEqual([[second, 'watch', 2]])
  } finally {
    engine.close()
    rmSync(dir, { recursive: true, force: true })
  }
})

it('routes a scheduled occurrence only to its instance binding and refuses a forged target', async () => {
  vi.useFakeTimers({ now: 100000 })
  const delivered: unknown[] = []
  const engine = new TriggerEngine(
    {
      onDispatch: (first, batch) => {
        delivered.push([first.source, first.convKey, first.payload.scheduled, batch.policy.target])
      }
    },
    bots
  )
  try {
    engine.start()
    const create = async (botId: string) =>
      (
        await engine.manage({
          op: 'create',
          templateId: 'builtin:schedule',
          patch: { enabled: true, botId, intervalMs: 10000, debounceMs: 0 }
        })
      ).createdId!
    const retained = await create('review')
    const removed = await create('watch')
    await engine.manage({ op: 'delete', id: removed })
    const forgery = await engine.ingest(
      { ...event, eventType: 'scheduled', source: retained },
      { target: 'watch' }
    )
    expect(forgery).toMatchObject({ accepted: false, blockedBy: 'host' })
    await vi.advanceTimersByTimeAsync(10000)
    await vi.waitFor(() => expect(engine.checkpoint(retained)?.cursor).toBe('110000'))
    expect(delivered).toEqual([[retained, retained, 110000, 'review']])
  } finally {
    engine.close()
  }
})

it('restores only approved subscriptions, validates drafts, and persists deactivation across plugin removal', async () => {
  vi.useFakeTimers()
  const dir = mkdtempSync(join(tmpdir(), 'trigger-subscriptions-'))
  const open = () => new TriggerEngine({ dbPath: join(dir, 'profile.sqlite') }, bots)
  const subscriptions = new Map<string, { project: unknown; cursor: string | null }>()
  const driver: PluginTriggerDriver = {
    startPush: (_contribution, id, config, cursor, signal) => {
      const stopped = Promise.withResolvers<void>()
      subscriptions.set(id, { project: config.project, cursor })
      signal.addEventListener(
        'abort',
        () => {
          subscriptions.delete(id)
          stopped.resolve()
        },
        { once: true }
      )
      return stopped.promise
    }
  }
  let engine = open()
  try {
    engine.start()
    engine.registerPlugin(pluginId, '1.0.0', [changes], driver)
    const draft = await engine.manage({ op: 'create', templateId, patch: {} })
    const first = draft.createdId!
    expect(draft.sources.find(({ id }) => id === first)).toMatchObject({
      name: 'Forge',
      pluginId,
      pluginVersion: '1.0.0',
      enabled: false,
      config: { pluginConfig: { drafts: false } }
    })
    await expect(
      engine.manage({ op: 'configure', id: first, patch: { enabled: true } })
    ).rejects.toThrow('project')
    await engine.manage({
      op: 'configure',
      id: first,
      patch: { enabled: true, pluginConfig: { project: 'acme/service' } }
    })
    const second = (
      await engine.manage({
        op: 'create',
        templateId,
        patch: { enabled: true, pluginConfig: { project: 'ops/deploy-scripts' } }
      })
    ).createdId!
    expect(await engine.pushPlugin(pluginId, 'changes', event, 'initial')).toMatchObject([
      { accepted: true, event: { source: first, trusted: false } },
      { accepted: true, event: { source: second, trusted: false } }
    ])
    await engine.pushPlugin(pluginId, 'changes', event, 'next', second)
    engine.close()
    expect(subscriptions.size).toBe(0)
    engine = open()
    engine.start()
    await engine.manage({ op: 'list' })
    const unregister = engine.registerPlugin(pluginId, '1.0.0', [changes], driver)
    expect(subscriptions.get(first)).toEqual({ project: 'acme/service', cursor: 'initial' })
    expect(subscriptions.get(second)).toEqual({ project: 'ops/deploy-scripts', cursor: 'next' })
    await engine.manage({
      op: 'configure',
      id: first,
      patch: { pluginConfig: { project: 'acme/service', drafts: true } }
    })
    expect(subscriptions.get(first)?.cursor).toBeNull()
    expect(subscriptions.get(second)?.cursor).toBe('next')
    unregister()
    expect(subscriptions.size).toBe(0)
    const inactive = await engine.manage({ op: 'templates' })
    expect(inactive.templates?.some(({ id }) => id === templateId)).toBe(false)
    expect(inactive.sources.find(({ id }) => id === first)).toMatchObject({
      enabled: false,
      health: 'plugin unavailable'
    })
    await expect(engine.pushPlugin(pluginId, 'changes', event)).rejects.toThrow('Unknown')
    await engine.manage({ op: 'delete', id: first })
    engine.close()
    engine = open()
    engine.registerPlugin(pluginId, '2.0.0', [changes], driver)
    engine.start()
    const restored = await engine.manage({ op: 'list' })
    expect(restored.sources.some(({ id }) => id === first)).toBe(false)
    expect(restored.sources.find(({ id }) => id === second)).toMatchObject({
      enabled: false,
      pluginVersion: '2.0.0',
      cursor: 'next'
    })
    expect(subscriptions.size).toBe(0)
  } finally {
    engine.close()
    rmSync(dir, { recursive: true, force: true })
  }
})

it('aborts a deleted pull and never accepts its late result into another instance', async () => {
  vi.useFakeTimers()
  const engine = new TriggerEngine({}, bots)
  const held = Promise.withResolvers<void>()
  const reading = new Map<string, AbortSignal>()
  try {
    engine.start()
    engine.registerPlugin(
      pluginId,
      '1.0.0',
      [{ ...changes, mode: 'stream', transport: 'pull', intervalMs: 60000 }],
      {
        pull: async (_contribution, id, config, _cursor, signal) => {
          reading.set(id, signal)
          if (config.project === 'acme/service') {
            await held.promise
          }
          return { cursor: String(config.project), events: [event] }
        }
      }
    )
    const create = async (project: string) =>
      (
        await engine.manage({
          op: 'create',
          templateId,
          patch: { enabled: true, debounceMs: 0, pluginConfig: { project } }
        })
      ).createdId!
    const removed = await create('acme/service')
    const active = await create('ops/deploy-scripts')
    await vi.advanceTimersByTimeAsync(0)
    await engine.manage({ op: 'delete', id: removed })
    expect(reading.get(removed)?.aborted).toBe(true)
    expect(reading.get(active)?.aborted).toBe(false)
    held.resolve()
    await vi.waitFor(() => expect(engine.checkpoint(active)?.cursor).toBe('ops/deploy-scripts'))
    const snapshot = await engine.manage({ op: 'list' })
    expect(snapshot.history.map(({ source, status }) => [source, status])).toEqual([
      [active, 'shadow']
    ])
    expect((await engine.getHost().journal.call('checkpoints')).has(removed)).toBe(false)
  } finally {
    held.resolve()
    engine.close()
  }
})

it('revokes a claimed batch when the binding changes during an asynchronous egress guard', async () => {
  vi.useFakeTimers()
  const dispatched: string[] = []
  const engine = new TriggerEngine(
    {
      onDispatch: (first) => {
        dispatched.push(first.source)
      }
    },
    bots
  )
  const entered = Promise.withResolvers<void>()
  const release = Promise.withResolvers<void>()
  try {
    engine.start()
    const id = (
      await engine.manage({
        op: 'create',
        templateId: 'builtin:schedule',
        patch: { botId: 'watch', enabled: true, debounceMs: 0 }
      })
    ).createdId!
    const unregister = engine.registerBeforeExternalAction('pause', async () => {
      entered.resolve()
      await release.promise
      return { allow: true }
    })
    const ingestion = engine.manage({ op: 'test', id, dryRun: false })
    await entered.promise
    await engine.manage({ op: 'delete', id })
    unregister()
    release.resolve()
    await expect(ingestion).rejects.toThrow('binding changed')
    expect(dispatched).toEqual([])
    expect((await engine.manage({ op: 'list' })).history).toEqual([])
  } finally {
    release.resolve()
    engine.close()
  }
})
