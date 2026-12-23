import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { OrchestrationDb } from '../runtime/orchestration/db/orchestration-db'
import { runBotHomeCommand } from '../runtime/orchestration/db/bot-home/events'
import type {
  BotHomeCommand,
  BotHomeResults
} from '../runtime/orchestration/db/bot-home/event-types'
import { botHomePage, validBotHomeReceipt } from './bot-home-receipt'
import { botInboxInputReady, botInboxPrompt } from './bot-tui-input'

const botId = 'reviewer'
const caller = { botId, generation: 4, incarnation: 'process-1', handle: 'term_home' }
const input = {
  botId,
  source: 'trigger' as const,
  sourceKey: 'batch-1',
  messageId: 'item-1',
  body: 'Inspect the build'
}
let store: OrchestrationDb

function run<C extends BotHomeCommand>(command: C, database = store) {
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the same command-result mapping as the DB worker client.
  return runBotHomeCommand(database.db, command) as BotHomeResults[C['kind']]
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  store = new OrchestrationDb(':memory:')
})

afterEach(() => {
  store.close()
  vi.useRealTimers()
})

describe('Bot Home inbox', () => {
  it('refuses a busy, unknown or blocked agent, a replaced foreground, and human draft edits', () => {
    const { id } = run({ kind: 'insert', input })
    const prompt = botInboxPrompt(id)
    const idle = { isRunningAgent: true, status: 'idle' as const }
    const screen = { source: 'screen' as const, status: 'running' as const }
    expect(botInboxInputReady('omp', 'omp', idle, screen)).toBe(true)
    for (const status of ['working', 'permission', null] as const) {
      expect(botInboxInputReady('omp', 'omp', { ...idle, status }, screen)).toBe(false)
    }
    expect(botInboxInputReady('omp', null, idle, screen)).toBe(false)
    expect(botInboxInputReady('omp', 'claude', idle, screen)).toBe(false)
    expect(botInboxInputReady('omp', 'omp', idle, { ...screen, draft: 'typing' })).toBe(false)
    expect(botInboxInputReady('claude', 'claude', idle, { ...screen, draft: prompt }, prompt)).toBe(
      true
    )
    expect(
      botInboxInputReady('claude', 'claude', idle, { ...screen, draft: `${prompt} edited` }, prompt)
    ).toBe(false)
    expect(botInboxInputReady('claude', 'claude', idle, screen, prompt)).toBe(false)
    expect(() => botInboxPrompt(`${id}\ncommand`)).toThrow('bot_inbox_invalid_id')
  })

  it('replays an admitted batch once, retaining the first complete payload behind a short opaque id', () => {
    const first = run({ kind: 'insert', input })
    expect(run({ kind: 'insert', input: { ...input, body: 'replayed' } })).toEqual(first)
    expect(run({ kind: 'count', botId })).toBe(1)
    expect(run({ kind: 'read', caller, id: first.id })).toBeNull()
    expect(run({ kind: 'claim', id: first.id, attempt: 0, caller })?.body).toBe(input.body)
    expect(run({ kind: 'claim', id: first.id, attempt: 0, caller })).toBeNull()
    expect(run({ kind: 'read', caller: { ...caller, botId: 'other' }, id: first.id })).toBeNull()
    expect(
      run({ kind: 'read', caller: { ...caller, incarnation: 'other' }, id: first.id })
    ).toBeNull()
    expect(run({ kind: 'read', caller: { ...caller, generation: 5 }, id: first.id })).toBeNull()
    run({ kind: 'pause', botId })
    expect(run({ kind: 'read', caller, id: first.id })).toBeNull()
    expect(run({ kind: 'ack', caller, id: first.id, attempt: 1 })).toBeNull()
  })

  it('withholds proof until the last page, binds it to the attempt and preserves split Unicode', () => {
    const body = `${'a'.repeat(4095)}\u{1d11e}${'b'.repeat(2048)}`
    const { id } = run({ kind: 'insert', input: { ...input, body } })
    const event = run({ kind: 'claim', id, caller, attempt: 0 })!
    const page = botHomePage(event)!
    expect(page).not.toHaveProperty('receipt')
    if (!('nextCursor' in page) || !page.nextCursor) {
      throw new Error('First page was missing a cursor')
    }
    expect(page.body).toBe('a'.repeat(4095))
    expect(botHomePage(event, `1.${page.nextCursor.split('.')[1]}`)).toBeNull()
    const last = botHomePage(event, page.nextCursor)!
    if (!('receipt' in last) || !last.receipt) {
      throw new Error('Last page was missing a receipt')
    }
    expect(page.body + last.body).toBe(body)
    expect(validBotHomeReceipt(event, last.receipt)).toBe(true)
    expect(validBotHomeReceipt({ ...event, messageId: 'forged' }, last.receipt)).toBe(false)
    expect(validBotHomeReceipt({ ...event, digest: 'changed' }, last.receipt)).toBe(false)
    run({ kind: 'written', id, attempt: 1, delayMs: 10_000 })
    expect(run({ kind: 'head', botId })).toBeNull()
    expect(run({ kind: 'acceptance', botId, operationId: event.operationId })).toBeNull()
    vi.setSystemTime(Date.now() + 10_001)
    const retry = run({ kind: 'claim', id, caller, attempt: 1 })!
    expect(retry.id).toBe(event.id)
    expect(botHomePage(retry, page.nextCursor)).toBeNull()
    expect(validBotHomeReceipt(retry, last.receipt)).toBe(false)
    expect(run({ kind: 'ack', caller, id, attempt: 1 })).toBeNull()
  })

  it('keeps an early ack across writer completion and never turns receipt into a second offer', () => {
    const { id, operationId } = run({ kind: 'insert', input })
    run({ kind: 'claim', caller, id, attempt: 0 })
    const at = run({ kind: 'ack', caller, id, attempt: 1 })
    expect(at).toBe(Date.now())
    run({ kind: 'written', id, attempt: 1, delayMs: 5000 })
    vi.setSystemTime(Date.now() + 6000)
    expect(run({ kind: 'ack', caller, id, attempt: 1 })).toBe(at)
    expect(run({ kind: 'acceptance', botId, operationId })).toMatchObject({
      id,
      acceptedAt: at,
      state: 'settled'
    })
    expect(run({ kind: 'insert', input })).toEqual({ id, operationId, acceptedAt: at })
    expect(run({ kind: 'due' })).toEqual([])
  })

  it('recovers an interrupted write in order and retries only settlement after Topic acceptance', () => {
    const topic = { ...input, source: 'topic' as const, sourceKey: 'mention-1' }
    const { id } = run({ kind: 'insert', input: topic })
    run({ kind: 'claim', caller, id, attempt: 0 })
    const next = run({ kind: 'insert', input })
    expect(run({ kind: 'due' })).toEqual([])
    expect(run({ kind: 'claim', caller, id: next.id, attempt: 0 })).toBeNull()
    vi.setSystemTime(Date.now() + 60_001)
    expect(run({ kind: 'due' })).toEqual([botId])
    const replacement = { ...caller, generation: 5, incarnation: 'replacement' }
    run({ kind: 'claim', caller: replacement, id, attempt: 1 })
    expect(run({ kind: 'ack', caller, id, attempt: 2 })).toBeNull()
    const at = run({ kind: 'ack', caller: replacement, id, attempt: 2 })
    expect(run({ kind: 'head', botId })).toMatchObject({ id, acceptedAt: at, state: 'accepted' })
    expect(run({ kind: 'claim', caller: replacement, id, attempt: 2 })).toBeNull()
    run({ kind: 'settle', id })
    expect(run({ kind: 'head', botId })?.id).toBe(next.id)
  })

  it('restores an accepted mailbox event after a crash and settles without writing again', () => {
    const directory = mkdtempSync(join(tmpdir(), 'bot-home-inbox-'))
    const file = join(directory, 'orchestration.sqlite')
    const mail = { ...input, source: 'mail' as const }
    const open = <T>(work: (database: OrchestrationDb) => T) => {
      const database = new OrchestrationDb(file)
      try {
        return work(database)
      } finally {
        database.close()
      }
    }
    try {
      const receipt = open((first) => {
        const { id, operationId } = run({ kind: 'insert', input: mail }, first)
        run({ kind: 'claim', caller, id, attempt: 0 }, first)
        const acceptedAt = run({ kind: 'ack', caller, id, attempt: 1 }, first)
        return { id, operationId, acceptedAt }
      })
      open((restored) => {
        const { id } = receipt
        expect(run({ kind: 'head', botId }, restored)).toMatchObject({
          ...receipt,
          state: 'accepted'
        })
        expect(run({ kind: 'claim', caller, id, attempt: 1 }, restored)).toBeNull()
        run({ kind: 'settle', id }, restored)
        expect(run({ kind: 'insert', input: mail }, restored)).toEqual(receipt)
        expect(run({ kind: 'due' }, restored)).toEqual([])
      })
    } finally {
      rmSync(directory, { force: true, recursive: true })
    }
  })

  it('keeps a written deadline across repeated opens and drains mixed sources in sequence', () => {
    const sources = ['setup', 'trigger', 'topic', 'automation'] as const
    const queue = sources.map((source) => run({ kind: 'insert', input: { ...input, source } }))
    for (const { id } of queue) {
      expect(run({ kind: 'head', botId })?.id).toBe(id)
      const event = run({ kind: 'claim', id, caller, attempt: 0 })!
      run({ kind: 'written', id, attempt: 1, delayMs: 30_000 })
      run({ kind: 'wake', botId })
      run({ kind: 'wake', botId })
      expect(run({ kind: 'due' })).toEqual([])
      run({ kind: 'ack', id, caller, attempt: 1 })
      if (event.source === 'topic') {
        expect(run({ kind: 'head', botId })).toMatchObject({ id, state: 'accepted' })
        run({ kind: 'settle', id })
      }
      expect(run({ kind: 'status', id })?.state).toBe('settled')
    }
    expect(run({ kind: 'count', botId })).toBe(0)
  })

  it('waits after a deliberate close, resumes oldest first on new mail and purges data on deletion', () => {
    const { id } = run({ kind: 'insert', input })
    run({ kind: 'pause', botId })
    run({ kind: 'insert', input })
    expect(run({ kind: 'due' })).toEqual([])
    const next = run({ kind: 'insert', input: { ...input, sourceKey: 'batch-2' } })
    expect(run({ kind: 'head', botId })?.id).toBe(id)
    run({ kind: 'claim', id, caller, attempt: 0 })
    run({ kind: 'cancel', id })
    expect(run({ kind: 'writing', id, attempt: 1 })).toBe(false)
    expect(run({ kind: 'ack', id, caller, attempt: 1 })).toBeNull()
    expect(run({ kind: 'head', botId })?.id).toBe(next.id)
    run({ kind: 'delete', botId })
    expect(run({ kind: 'status', id: next.id })).toBeNull()
    expect(run({ kind: 'status', id })).toBeNull()
  })
})
