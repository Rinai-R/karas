import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { LOCAL_EXECUTION_HOST_ID } from '../../../src/shared/execution-host/execution-host'
import { DEFAULT_BOT_SIDEBAR_VIEW } from '../../../src/shared/bots/bot-sidebar-view'
import type { BotComputerAnswer } from './bot-link-host-reads'
import { phoneBotSchema } from './host-bots-operations'
import { hostBotsKey } from './host-bots-read'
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
  keepRecord,
  setKeptBotsRevoked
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

const local = {
  pairedHostId: 'host-b',
  executionHost: LOCAL_EXECUTION_HOST_ID,
  key: hostBotsKey('host-b')
} as const
const server = {
  pairedHostId: 'host-b',
  executionHost: 'runtime:studio',
  key: hostBotsKey('host-b', 'runtime:studio')
} as const
const unreadable = { kind: 'unreadable' } as const
const missingInventory = {
  ...local,
  key: hostBotsKey('host-b', 'relay-inventory'),
  answer: unreadable
}

function listing(name: string): BotComputerAnswer['answer'] {
  const bot = phoneBotSchema.parse({
    id: 'b',
    name,
    folder: 'bot',
    folderWorkspaceId: 'fw-b',
    agent: 'claude',
    paused: false,
    avatar: null,
    notifications: { needsPermission: false, taskComplete: false, couldNotFinish: false },
    members: [],
    slack: null,
    linear: null,
    github: null,
    google: false
  })
  return {
    kind: 'bots',
    bots: [bot],
    hideBotCreated: false,
    view: DEFAULT_BOT_SIDEBAR_VIEW,
    enabled: true,
    takesCreate: true,
    takesTemplates: true,
    waits: {},
    needsYou: {}
  }
}

function rooms(name: string): HomeComputerBots['groupsByKey'] {
  return {
    [local.key]: [
      {
        id: 'room',
        name,
        hostId: 'local',
        revision: 1,
        folder: 'room',
        folderWorkspaceId: 'fw-room',
        createdAt: 1,
        members: [{ botId: 'b', sessionId: 'session' }],
        formerSessionIds: [],
        replyMode: { kind: 'all' }
      }
    ]
  }
}

function refresh(
  readAt: number,
  answers: BotComputerAnswer[],
  groupsByKey: HomeComputerBots['groupsByKey'] = {}
) {
  foldKeptHomeComputer(
    'host-b',
    { readAt, answers, groupsByKey, accessRequests: {}, epoch: 'current' },
    {}
  )
}

async function reload() {
  flushKeptBotRecords()
  await vi.advanceTimersByTimeAsync(0)
  forgetKeptBots('host-b')
  await hydrateKeptHomeComputers(['host-b'])
  return keptHomeComputers().get('host-b')?.kept
}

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

  it.each(['stale', 'empty'])(
    'keeps the last successful listing and groups through unlock and reload with %s disk',
    async (diskState) => {
      if (diskState === 'stale') {
        keepComputerBots('host-b', {
          answers: [{ ...local, answer: listing('Old'), readAt: 500 }],
          groupsByKey: rooms('Old room'),
          lastActivity: {}
        })
        expect((await reload())?.answers[0]?.answer).toMatchObject({ bots: [{ name: 'Old' }] })
        forgetKeptBots('host-b')
      }
      disk.available = false
      await hydrateKeptHomeComputers(['host-b'])
      refresh(1000, [{ ...local, answer: listing('New') }], rooms('New room'))
      refresh(2000, [{ ...local, answer: unreadable }])
      const expected = {
        answers: [{ readAt: 1000, answer: { bots: [{ name: 'New' }] } }],
        groupsByKey: rooms('New room')
      }
      expect(keptHomeComputers().get('host-b')?.kept).toMatchObject(expected)
      disk.available = true
      await hydrateKeptHomeComputers(['host-b'], true)
      expect.soft(keptHomeComputers().get('host-b')?.kept).toMatchObject(expected)
      expect(await reload()).toMatchObject(expected)
    }
  )

  it('fills only missing answers from disk and keeps an explicit group removal during retry', async () => {
    const offline = { ...server, answer: listing('Offline'), readAt: 500 }
    keepComputerBots('host-b', {
      answers: [{ ...local, answer: listing('Old'), readAt: 500 }, offline],
      groupsByKey: rooms('Removed'),
      lastActivity: {}
    })
    await vi.advanceTimersByTimeAsync(0)
    forgetKeptBots('host-b')
    disk.available = false
    await hydrateKeptHomeComputers(['host-b'])
    refresh(
      1000,
      [
        { ...local, answer: listing('New') },
        { ...server, answer: unreadable }
      ],
      { [local.key]: [] }
    )
    disk.available = true
    const retry = hydrateKeptHomeComputers(['host-b'], true)
    refresh(2000, [{ ...local, answer: unreadable }, missingInventory])
    await retry
    expect(await reload()).toMatchObject({
      answers: [{ readAt: 1000, answer: { bots: [{ name: 'New' }] } }, offline],
      groupsByKey: { [local.key]: [] }
    })
  })

  it('does not resurrect a replaced installation or a removed server after a later inventory failure', async () => {
    keepComputerBots('host-b', {
      answers: [local, server].map((entry) => ({
        ...entry,
        installationId: 'old',
        answer: listing('Old'),
        readAt: 500
      })),
      groupsByKey: rooms('Old'),
      lastActivity: {}
    })
    await vi.advanceTimersByTimeAsync(0)
    forgetKeptBots('host-b')
    disk.available = false
    await hydrateKeptHomeComputers(['host-b'])
    refresh(1000, [{ ...local, installationId: 'new', answer: unreadable }])
    refresh(2000, [{ ...local, answer: unreadable }, missingInventory])
    disk.available = true
    await hydrateKeptHomeComputers(['host-b'], true)
    expect(await reload()).toMatchObject({ answers: [], groupsByKey: {} })
  })

  it.each(['same', 'different', 'disabled', 'missing-id', 'legacy'])(
    'uses disk rooms only for a compatible live listing (%s)',
    async (scenario) => {
      keepComputerBots('host-b', {
        answers: [
          {
            ...local,
            installationId: scenario === 'legacy' ? undefined : 'original',
            answer: listing('Old'),
            readAt: 500
          }
        ],
        groupsByKey: rooms('Saved'),
        lastActivity: {}
      })
      await vi.advanceTimersByTimeAsync(0)
      forgetKeptBots('host-b')
      disk.available = false
      await hydrateKeptHomeComputers(['host-b'])
      if (scenario === 'disabled') {
        refresh(800, [{ ...local, installationId: 'original', answer: { kind: 'no-capability' } }])
      }
      const installationId =
        scenario === 'missing-id' || scenario === 'legacy'
          ? undefined
          : scenario === 'different'
            ? 'replacement'
            : 'original'
      refresh(1000, [{ ...local, installationId, answer: listing('New') }])
      refresh(2000, [{ ...local, answer: unreadable }])
      disk.available = true
      await hydrateKeptHomeComputers(['host-b'], true)
      const kept = await reload()
      expect(kept?.answers).toMatchObject([{ readAt: 1000, answer: { bots: [{ name: 'New' }] } }])
      expect(kept?.answers[0]?.installationId).toBe(installationId)
      expect(kept?.groupsByKey).toEqual(
        scenario === 'same' || scenario === 'legacy' ? rooms('Saved') : {}
      )
    }
  )

  it('retains unknown servers but not an incompatible local answer across failed inventories', async () => {
    const offline = { ...server, answer: listing('Offline'), readAt: 500 }
    keepComputerBots('host-b', {
      answers: [{ ...local, answer: listing('Old'), readAt: 500 }, offline],
      groupsByKey: rooms('Saved'),
      lastActivity: {}
    })
    await vi.advanceTimersByTimeAsync(0)
    forgetKeptBots('host-b')
    disk.available = false
    await hydrateKeptHomeComputers(['host-b'])
    refresh(1000, [{ ...local, installationId: 'new', answer: unreadable }, missingInventory])
    await hydrateKeptHomeComputers(['host-b'], true)
    refresh(2000, [{ ...local, answer: unreadable }, missingInventory])
    disk.available = true
    await hydrateKeptHomeComputers(['host-b'], true)
    expect((await reload())?.answers).toMatchObject([offline])
  })

  it('does not revive disk rooms after a change of installation and a switch back', async () => {
    keepComputerBots('host-b', {
      answers: [{ ...local, installationId: 'first', answer: listing('Old'), readAt: 500 }],
      groupsByKey: rooms('Old'),
      lastActivity: {}
    })
    await vi.advanceTimersByTimeAsync(0)
    forgetKeptBots('host-b')
    disk.available = false
    await hydrateKeptHomeComputers(['host-b'])
    refresh(800, [{ ...local, installationId: 'first', answer: unreadable }, missingInventory])
    refresh(900, [{ ...local, installationId: 'second', answer: unreadable }, missingInventory])
    refresh(1000, [
      { ...local, installationId: 'first', answer: listing('Back') },
      missingInventory
    ])
    disk.available = true
    await hydrateKeptHomeComputers(['host-b'], true)
    expect((await reload())?.groupsByKey).toEqual({})
  })

  it('discards locked results when access is revoked during unlock', async () => {
    disk.available = false
    await hydrateKeptHomeComputers(['host-b'])
    refresh(1000, [{ ...local, answer: listing('New') }], rooms('New room'))
    disk.available = true
    const retry = hydrateKeptHomeComputers(['host-b'], true)
    setKeptBotsRevoked('host-b', true)
    await retry
    flushKeptBotRecords()
    await vi.advanceTimersByTimeAsync(0)
    expect(keptHomeComputers().has('host-b')).toBe(false)
    expect(disk.writes).toEqual([])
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
