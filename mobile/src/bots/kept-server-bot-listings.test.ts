import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { LOCAL_EXECUTION_HOST_ID } from '../../../src/shared/execution-host/execution-host'
import type { HomeComputerBots } from '../home/bots/home-bots-query'
import { keepComputerBots } from './kept-computer-bots'
import {
  foldKeptHomeComputer,
  hydrateKeptHomeComputers,
  keptHomeComputers
} from '../home/bots/kept-home-computers'
import {
  flushKeptBotRecords,
  forgetKeptBots,
  KEEP_SERVER_BOTS_AFTER_MS,
  keepRecord
} from './kept-server-bot-listings'

const disk = vi.hoisted(() => ({
  available: true,
  rows: new Map<string, string | null>(),
  writes: [] as { hostId: string; key: string; value: string | null }[]
}))

vi.mock('./kept-server-bot-store', () => ({
  keptServerBotStore: async () => ({
    async read(hostId: string, _table: string, keys: readonly string[]) {
      if (!disk.available) {
        return { status: 'unavailable' as const }
      }
      return {
        status: 'ok' as const,
        values: keys.map((key) => disk.rows.get(`${hostId}\n${key}`) ?? null)
      }
    },
    async write(
      hostId: string,
      _table: string,
      ops: readonly { key: string; value: string | null }[]
    ) {
      if (!disk.available) {
        return { written: false as const, refusal: 'unavailable' as const }
      }
      for (const op of ops) {
        disk.rows.set(`${hostId}\n${op.key}`, op.value)
        disk.writes.push({ hostId, key: op.key, value: op.value })
      }
      return { written: true as const }
    }
  })
}))

describe('kept bot cache persistence and recovery', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    disk.available = true
    disk.rows.clear()
    disk.writes.length = 0
  })

  afterEach(() => {
    forgetKeptBots('host-a')
    forgetKeptBots('host-b')
    vi.useRealTimers()
  })

  it('persists the first bot cache copy immediately and flushes debounced updates on background', async () => {
    keepRecord('host-a', 'bots.k', '{"v":1}')
    await vi.advanceTimersByTimeAsync(0)
    expect(disk.writes).toEqual([{ hostId: 'host-a', key: 'bots.k', value: '{"v":1}' }])

    // Subsequent burst update is debounced, then flushed immediately when the app leaves active.
    keepRecord('host-a', 'bots.k', '{"v":2}')
    await vi.advanceTimersByTimeAsync(KEEP_SERVER_BOTS_AFTER_MS - 100)
    expect(disk.writes).toHaveLength(1)

    flushKeptBotRecords()
    await vi.advanceTimersByTimeAsync(0)
    expect(disk.writes).toEqual([
      { hostId: 'host-a', key: 'bots.k', value: '{"v":1}' },
      { hostId: 'host-a', key: 'bots.k', value: '{"v":2}' }
    ])

    // Explicit flush is idempotent when nothing is pending.
    flushKeptBotRecords()
    await vi.advanceTimersByTimeAsync(0)
    expect(disk.writes).toHaveLength(2)
  })

  it('drops pending writes and outstanding reads when the pairing is removed', async () => {
    keepRecord('host-a', 'bots.k', 'first')
    keepRecord('host-a', 'bots.k', 'second')
    const restore = hydrateKeptHomeComputers(['host-a'])
    forgetKeptBots('host-a')
    flushKeptBotRecords()
    await restore
    await vi.advanceTimersByTimeAsync(KEEP_SERVER_BOTS_AFTER_MS)
    expect(disk.writes).toEqual([])
    expect(keptHomeComputers().has('host-a')).toBe(false)
  })

  it('recovers an offline answer from disk when the first live read was incomplete', async () => {
    const saved = {
      key: `host-b\n${LOCAL_EXECUTION_HOST_ID}`,
      pairedHostId: 'host-b',
      executionHost: LOCAL_EXECUTION_HOST_ID,
      answer: { kind: 'no-capability' },
      readAt: 500
    } as const
    keepComputerBots('host-b', {
      answers: [saved],
      groupsByKey: {},
      lastActivity: { previous: 80 }
    })
    await vi.advanceTimersByTimeAsync(0)
    forgetKeptBots('host-b')
    disk.available = false
    await hydrateKeptHomeComputers(['host-b'])
    foldKeptHomeComputer(
      'host-b',
      {
        answers: [{ ...saved, answer: { kind: 'unreachable' } }],
        groupsByKey: {},
        accessRequests: {},
        epoch: 'e2',
        readAt: 1000
      },
      { newest: 90 }
    )
    disk.available = true
    await hydrateKeptHomeComputers(['host-b'], true)
    expect(keptHomeComputers().get('host-b')?.kept).toEqual({
      answers: [saved],
      groupsByKey: {},
      lastActivity: { previous: 80, newest: 90 }
    })
    flushKeptBotRecords()
    await vi.advanceTimersByTimeAsync(0)
    forgetKeptBots('host-b')
    await hydrateKeptHomeComputers(['host-b'])
    expect(keptHomeComputers().get('host-b')?.kept?.answers).toEqual([saved])
  })

  it('retries an identical first copy after a failed write', async () => {
    disk.available = false
    keepRecord('host-a', 'bots.k', 'value')
    await vi.advanceTimersByTimeAsync(0)
    disk.available = true
    keepRecord('host-a', 'bots.k', 'value')
    await vi.advanceTimersByTimeAsync(0)
    expect(disk.writes).toEqual([{ hostId: 'host-a', key: 'bots.k', value: 'value' }])
  })

  it('recovers from temporary unreadable store state and preserves live folds across reconnects', async () => {
    disk.available = false
    await hydrateKeptHomeComputers(['host-b'])
    expect(keptHomeComputers().get('host-b')?.hydration).toBe('unreadable')

    const liveRead: HomeComputerBots = {
      answers: [
        {
          key: `host-b\n${LOCAL_EXECUTION_HOST_ID}`,
          pairedHostId: 'host-b',
          executionHost: LOCAL_EXECUTION_HOST_ID,
          answer: { kind: 'no-capability' }
        }
      ],
      groupsByKey: {},
      accessRequests: {},
      epoch: 'e1',
      readAt: 1000
    }
    // The key can unlock before we have read the previous copy. Do not overwrite it yet.
    disk.available = true
    foldKeptHomeComputer('host-b', liveRead, {})
    await vi.advanceTimersByTimeAsync(0)
    expect(keptHomeComputers().get('host-b')?.kept?.answers).toHaveLength(1)
    expect(disk.writes).toHaveLength(0)

    await hydrateKeptHomeComputers(['host-b'], true)
    await vi.advanceTimersByTimeAsync(0)
    expect(keptHomeComputers().get('host-b')?.hydration).toBe('done')
    expect(keptHomeComputers().get('host-b')?.kept?.answers).toHaveLength(1)
    expect(disk.writes).toHaveLength(1)
  })
})
