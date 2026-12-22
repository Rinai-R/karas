import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, expect, it, vi } from 'vitest'
import { TriggerEngine } from './trigger-engine'
import { PluginTriggerHost } from './plugin-trigger-host'
import { configureTrigger, initialCheckpoint, pollTrigger } from './trigger-scheduler'
import { builtinTriggers, triggerDefaults } from './trigger-templates'
import { feishuShadowEvent } from './trigger-streams'
import type { PluginTriggerEvent } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import { parsePluginManifest } from '../../../shared/plugins/manifest/plugin-manifest'

const bots = () => [{ id: 'bot', name: 'Review' }]
const schedule = 'builtin:schedule'
const loop = 'builtin:loop'
const shadow = 'builtin:feishu-stream'
const event = {
  source: 'inbox',
  eventType: 'message',
  convKey: 'thread',
  dedupeKey: 'first',
  trusted: true,
  payload: {}
}
afterEach(() => {
  vi.useRealTimers()
})

it('keeps pending batches, seen keys, bindings and push cursors on disk across restart, then expires keys', async () => {
  vi.useFakeTimers({ now: 100000 })
  const dir = mkdtempSync(join(tmpdir(), 'trigger-restart-'))
  const binding = { enabled: true, botId: 'bot', debounceMs: 10000, maxWaitMs: 20000 }
  const delivered: string[][] = []
  const open = () =>
    new TriggerEngine(
      {
        dbPath: join(dir, 'profile.sqlite'),
        now: () => Date.now(),
        onDispatch: (_, batch) => {
          delivered.push(batch.events.map((e) => e.dedupeKey))
        }
      },
      bots
    )
  let engine = open()
  try {
    engine.start()
    await engine.manage({ op: 'configure', id: schedule, patch: binding })
    await engine.manage({ op: 'configure', id: shadow, patch: { enabled: true } })
    await engine.push(shadow, feishuShadowEvent('1', 'chat', 'private'), 'C1')
    await engine.manage({ op: 'test', id: schedule, key: 'batch', dryRun: false })
    await engine.manage({ op: 'configure', id: schedule, patch: { prompt: 'Review again' } })
    await engine.manage({ op: 'configure', id: schedule, patch: binding })
    engine.close()
    engine = open()
    engine.start()
    const snapshot = await engine.manage({ op: 'test', id: schedule, key: 'batch', dryRun: false })
    expect(snapshot.result).toBe('0 accepted · 3 duplicate')
    expect(snapshot.sources.find((s) => s.id === shadow)).toMatchObject({
      cursor: 'C1',
      health: 'shadow'
    })
    vi.setSystemTime(Date.now() + 20001)
    await engine.getHost().flush()
    expect(delivered).toEqual([['test/live/batch/1', 'test/live/batch/2']])
    expect((await engine.manage({ op: 'list' })).history.map((h) => h.status)).toEqual([
      'delivered',
      'shadow'
    ])
    vi.setSystemTime(Date.now() + 7 * 86400000)
    expect(
      (await engine.manage({ op: 'test', id: schedule, key: 'batch', dryRun: false })).result
    ).toBe('2 accepted · 1 duplicate')
  } finally {
    engine.close()
    rmSync(dir, { recursive: true, force: true })
  }
})

it('slides the quiet window independently per conversation and caps it at maxWait', async () => {
  vi.useFakeTimers({ now: 1000 })
  const sent: string[][] = []
  const host = new PluginTriggerHost({
    onDispatch: (_, batch) => {
      sent.push(batch.events.map((e) => e.dedupeKey))
    }
  })
  const add = (dedupeKey: string, convKey = 'one') =>
    host.ingestEvent({ ...event, dedupeKey, convKey }, { debounceMs: 100, maxWaitMs: 250 })
  try {
    await add('a')
    await add('b', 'two')
    await vi.advanceTimersByTimeAsync(80)
    await add('c')
    await vi.advanceTimersByTimeAsync(80)
    await host.flush()
    expect(sent).toEqual([['b']])
    await add('d')
    await vi.advanceTimersByTimeAsync(89)
    await add('e')
    expect(sent).toHaveLength(1)
    await vi.advanceTimersByTimeAsync(1)
    await host.flush()
    expect(sent[1]).toEqual(['a', 'c', 'd', 'e'])
  } finally {
    host.close()
  }
})

it('enforces trust at registration, router and egress, even on a forged trusted push', async () => {
  vi.useFakeTimers()
  const sent: PluginTriggerEvent[] = []
  const engine = new TriggerEngine(
    {
      onDispatch: (e) => {
        sent.push(e)
      }
    },
    bots
  )
  try {
    engine.start()
    const declaration = {
      id: 'feed',
      source: 'feed',
      description: 'Review',
      eventTypes: ['message']
    }
    expect(() =>
      engine.registerPlugin('example.forge', '1.0.0', [{ ...declaration, defaultTrusted: true }])
    ).toThrow('trust')
    engine.registerPlugin('example.forge', '1.0.0', [declaration])
    engine.registerPlugin('example.other', '1.0.0', [declaration])
    const { createdId } = await engine.manage({
      op: 'create',
      templateId: 'example.forge:feed',
      patch: { enabled: true }
    })
    const id = createdId!
    await expect(engine.manage({ op: 'configure', id, patch: { botId: 'bot' } })).rejects.toThrow(
      'Shadow'
    )
    await expect(engine.pushPlugin('example.other', 'feed', event, 'forged', id)).rejects.toThrow(
      'instance'
    )
    await expect(
      engine.pushPlugin('example.forge', 'feed', event, 'forged', shadow)
    ).rejects.toThrow('instance')
    expect(
      await engine.pushPlugin(
        'example.forge',
        'feed',
        { ...event, eventType: 'undeclared' },
        'forged',
        id
      )
    ).toMatchObject([{ accepted: false, code: 'unregistered_source' }])
    expect(engine.checkpoint(id)?.cursor).toBeNull()
    expect(
      await engine.pushPlugin('example.forge', 'feed', { ...event, source: schedule }, 'C1', id)
    ).toMatchObject([
      {
        accepted: true,
        event: { source: id, trusted: false }
      }
    ])
    expect(engine.checkpoint(id)?.cursor).toBe('C1')
    await engine.ingest({ ...event, source: id, dedupeKey: 'direct' }, { shadow: false })
    expect(
      await engine.ingest({ ...event, source: schedule, eventType: 'scheduled', trusted: false })
    ).toMatchObject({ blockedBy: 'source-trust' })
    expect(
      await engine.checkEgress({ kind: 'bot.item', target: 'bot', trusted: false, payload: {} })
    ).toMatchObject({ allow: false })
    await vi.advanceTimersByTimeAsync(500)
    await engine.getHost().flush()
    expect(sent).toEqual([])
    expect((await engine.manage({ op: 'list' })).history[0]?.status).toBe('shadow')
  } finally {
    engine.close()
  }
})

it.each([{ enabled: false }, { botId: 'other' }])(
  'cancels outstanding work on %o and never dispatches dry runs',
  async (patch) => {
    vi.useFakeTimers()
    const dispatched: PluginTriggerEvent[] = []
    const engine = new TriggerEngine(
      {
        onDispatch: (e) => {
          dispatched.push(e)
        }
      },
      () => [...bots(), { id: 'other', name: 'Other' }]
    )
    try {
      engine.start()
      await engine.manage({ op: 'configure', id: schedule, patch: { enabled: true, botId: 'bot' } })
      await engine.manage({ op: 'test', id: schedule, dryRun: false })
      await engine.manage({ op: 'configure', id: schedule, patch })
      await engine.manage({ op: 'test', id: schedule, dryRun: true })
      await vi.advanceTimersByTimeAsync(500)
      await engine.getHost().flush()
      expect(dispatched).toEqual([])
      expect((await engine.manage({ op: 'list' })).history.map((h) => h.status)).toEqual([
        'dry-run',
        'cancelled'
      ])
    } finally {
      engine.close()
    }
  }
)

it.each([
  [2, 300000, 'round limit'],
  [5, 90000, 'budget exhausted']
] as const)(
  'preserves a running loop through retries with %i rounds and %i ms',
  async (maxRounds, budgetMs, reason) => {
    const source = builtinTriggers.find((s) => s.id === loop)!
    const patch = {
      enabled: true,
      botId: 'bot',
      intervalMs: 60000,
      maxRounds,
      budgetMs,
      backoff: 2,
      debounceMs: 0
    }
    let state = initialCheckpoint(source, patch, 0)
    const rounds: unknown[] = []
    const signal = new AbortController().signal
    for (const now of [0, 100, 200, 300, 59999, 60000, 90000]) {
      if (now > 0 && now <= 300) {
        state = configureTrigger(
          source,
          state,
          now === 300 ? { prompt: 'Watch again' } : patch,
          now,
          false,
          () => true
        )
      }
      await pollTrigger(source, state, {
        now: () => now,
        signal,
        emit: async (e) => {
          rounds.push([now, e.payload.round])
        }
      })
    }
    expect(rounds).toEqual([
      [0, 1],
      [60000, 2]
    ])
    expect(state).toMatchObject({ health: reason, next: null, config: { enabled: false } })
  }
)

it('selects the latest zoned slot only once and skips an interval outside offline grace', async () => {
  const source = builtinTriggers.find((s) => s.id === schedule)!
  const start = Date.parse('2026-12-01T00:00:00Z')
  const config = {
    ...triggerDefaults(source),
    timezone: 'Asia/Tokyo',
    enabled: true,
    botId: 'bot',
    graceMs: 5000
  }
  const state = initialCheckpoint(source, config, start)
  const events: PluginTriggerEvent[] = []
  const poll = {
    now: () => start + 2 * 86400000 + 5000,
    signal: new AbortController().signal,
    emit: async (e: PluginTriggerEvent) => {
      events.push(e)
    }
  }
  await pollTrigger(source, state, poll)
  await pollTrigger(source, state, poll)
  const interval = initialCheckpoint(source, { ...config, cron: null, intervalMs: 60000 }, start)
  await pollTrigger(source, interval, { ...poll, now: () => start + 66000 })
  expect(interval.health).toBe('outside grace')
  expect(events.map((e) => e.payload.scheduled)).toEqual([Date.parse('2026-12-03T00:00:00Z')])
})

it.each([
  ['condition met', 4, 12000, true],
  ['round limit', 3, 12000, false],
  ['budget exhausted', 4, 2500, false]
] as const)(
  'stops a watch at %s and backs off between polls',
  async (reason, maxRounds, budgetMs, done) => {
    const source = builtinTriggers.find((s) => s.id === loop)!
    const state = initialCheckpoint(
      source,
      { enabled: true, botId: 'bot', intervalMs: 1000, backoff: 2, maxRounds, budgetMs },
      0
    )
    const calls: number[] = []
    const emitted: number[] = []
    for (const now of [0, 500, 1000, 2000, 2500, 3000, 7000, 13000]) {
      await pollTrigger(source, state, {
        now: () => now,
        signal: new AbortController().signal,
        condition: async () => {
          calls.push(now)
          return done && calls.length === 3
        },
        emit: async () => {
          emitted.push(now)
        }
      })
    }
    expect(calls).toEqual(budgetMs === 2500 ? [0, 1000] : [0, 1000, 3000])
    expect(emitted).toEqual(done ? [3000] : [])
    expect(state).toMatchObject({ health: reason, next: null, config: { enabled: false } })
  }
)

it('accepts declarative schedules but rejects ambiguous cadence and self-granted trust', () => {
  const declaration = {
    id: 'daily',
    source: 'daily',
    description: 'Review',
    eventTypes: ['tick'],
    mode: 'schedule',
    cron: '0 9 * * *'
  }
  const manifest = (patch: object) =>
    parsePluginManifest({
      manifestVersion: 1,
      id: 'reviews',
      publisher: 'example',
      name: 'Reviews',
      version: '1.0.0',
      pluginApi: 1,
      engines: { orca: '>=1.0.0' },
      contributes: { triggers: [{ ...declaration, ...patch }] }
    })
  expect(manifest({})).toHaveProperty('manifest')
  expect(manifest({ defaultTrusted: true })).toHaveProperty('error')
  expect(manifest({ intervalMs: 5000 })).toHaveProperty('error')
})
