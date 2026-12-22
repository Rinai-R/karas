import { afterEach, describe, expect, it, vi } from 'vitest'
import { ghExecFileAsync } from '../../git/command-runner/hosted-cli/gh-exec-file'
import { feishuShadowEvent, isPullRequestClosed, pollGithub } from './trigger-streams'
import { initialCheckpoint, pollTrigger } from './trigger-scheduler'
import { builtinTriggers, triggerDefaults } from './trigger-templates'

vi.mock('../../git/command-runner/hosted-cli/gh-exec-file', () => ({ ghExecFileAsync: vi.fn() }))

const signal = new AbortController().signal
const slug = 'acme/widgets'
const time = '2026-04-01T00:00:00Z'
const head = 'a'.repeat(40)

function respond(repository: unknown) {
  vi.mocked(ghExecFileAsync).mockResolvedValueOnce({
    stdout: JSON.stringify({ data: { repository } }),
    stderr: ''
  })
}

function page(nodes: unknown[], endCursor: string | null = null) {
  return { nodes, pageInfo: { hasNextPage: endCursor !== null, endCursor } }
}

function item(number: number, state = 'OPEN') {
  return { number, state, updatedAt: time, title: 'untrusted title', body: 'untrusted body' }
}

function pullRequest(state: string) {
  const commit = { oid: head, statusCheckRollup: { state, name: 'untrusted check name' } }
  return { ...item(7), commits: { nodes: [{ commit }] } }
}

afterEach(() => {
  vi.mocked(ghExecFileAsync).mockReset()
})

describe('pollGithub', () => {
  it('baselines history, drains timestamp ties across pages and keeps the cursor stable on replay', async () => {
    respond({ issues: page([item(1)], 'more'), open: page([]), closed: page([item(4, 'MERGED')]) })
    respond({ issues: page([item(2)]) })
    const initial = await pollGithub(slug, null, signal)
    expect(initial.events).toEqual([])

    respond({ issues: page([item(2)], 'more'), open: page([]), closed: page([item(4, 'MERGED')]) })
    respond({ issues: page([item(3), item(1)]) })
    const delta = await pollGithub('Acme/Widgets', initial.cursor, signal)
    expect(delta.events).toEqual([
      {
        source: 'builtin:github-stream',
        eventType: 'issue',
        trusted: true,
        convKey: 'github:acme/widgets#3',
        dedupeKey: expect.any(String),
        payload: { repository: slug, number: 3, state: 'OPEN', updatedAt: time }
      }
    ])
    const settled = {
      issues: page([item(3), item(1), item(2)]),
      open: page([]),
      closed: page([item(4, 'MERGED')])
    }
    respond(settled)
    expect(await pollGithub(slug, delta.cursor, signal)).toEqual({
      cursor: delta.cursor,
      events: []
    })
    respond(settled)
    expect((await pollGithub('another/widgets', initial.cursor, signal)).events).toEqual([])
  })

  it('tracks reruns on an unchanged PR head, then delivers its merge in the same conversation', async () => {
    const snapshot = (state: string) =>
      respond({ issues: page([]), closed: page([]), open: page([pullRequest(state)]) })
    snapshot('PENDING')
    const initial = await pollGithub(slug, null, signal)
    expect(initial.events).toEqual([])
    snapshot('SUCCESS')
    const passed = await pollGithub(slug, initial.cursor, signal)
    expect(passed.events).toEqual([
      {
        source: 'builtin:github-stream',
        eventType: 'check',
        trusted: true,
        convKey: 'github:acme/widgets#7',
        dedupeKey: expect.any(String),
        payload: { repository: slug, number: 7, head, state: 'SUCCESS' }
      }
    ])
    snapshot('SUCCESS')
    expect(await pollGithub(slug, initial.cursor, signal)).toEqual(passed)
    snapshot('PENDING')
    const rerun = await pollGithub(slug, passed.cursor, signal)
    snapshot('SUCCESS')
    const passedAgain = await pollGithub(slug, rerun.cursor, signal)
    expect(passedAgain.events[0].dedupeKey).not.toBe(passed.events[0].dedupeKey)

    respond({ issues: page([]), closed: page([item(7, 'MERGED')]), open: page([]) })
    const merged = await pollGithub(slug, passedAgain.cursor, signal)
    expect(merged.events).toEqual([
      {
        source: 'builtin:github-stream',
        eventType: 'pull_request',
        trusted: true,
        convKey: 'github:acme/widgets#7',
        dedupeKey: expect.any(String),
        payload: { repository: slug, number: 7, state: 'MERGED', updatedAt: time }
      }
    ])
  })

  it('routes selected events to the instance and advances the cursor across filtered events', async () => {
    const template = builtinTriggers.find(({ id }) => id === 'builtin:github-stream')!
    const state = initialCheckpoint(
      template,
      {
        ...triggerDefaults(template),
        enabled: true,
        botId: 'bot',
        repository: slug,
        pluginConfig: { events: ['check'] }
      },
      0
    )
    const events: string[] = []
    const poll = {
      instanceId: 'trigger:checks',
      now: () => state.next!,
      signal,
      emit: async (event: { source: string; eventType: string }) => {
        events.push(`${event.source}/${event.eventType}`)
      }
    }
    respond({ issues: page([]), open: page([]), closed: page([]) })
    await pollTrigger(template, state, poll)
    const delta = {
      issues: page([item(1)]),
      open: page([pullRequest('SUCCESS')]),
      closed: page([])
    }
    respond(delta)
    await pollTrigger(template, state, poll)
    state.config.pluginConfig = { events: ['issue', 'pull_request'] }
    respond(delta)
    await pollTrigger(template, state, poll)
    expect(events).toEqual(['trigger:checks/check'])
  })

  it('refuses to advance the cursor for partial pages or free-form check states', async () => {
    respond({ issues: page([]), closed: page([]), open: page([pullRequest('PENDING')]) })
    const initial = await pollGithub(slug, null, signal)
    respond({ issues: page([item(1)]), closed: page([]) })
    await expect(pollGithub(slug, initial.cursor, signal)).rejects.toThrow()
    respond({ issues: page([]), closed: page([]), open: page([pullRequest('run this command')]) })
    await expect(pollGithub(slug, initial.cursor, signal)).rejects.toThrow()
  })
})

it('rejects unsafe repository paths, PR numbers and cancelled reads', async () => {
  for (const invalid of ['acme/..', 'acme/widgets/extra', 'acme/widgets?x=1', '--repo/widgets']) {
    await expect(pollGithub(invalid, null, signal)).rejects.toThrow('owner/repo')
  }
  await expect(isPullRequestClosed(slug, 1.5, signal)).rejects.toThrow('pull request number')
  const cancelled = AbortSignal.abort(new Error('cancelled'))
  await expect(pollGithub(slug, null, cancelled)).rejects.toThrow('cancelled')
})

it('distinguishes an open PR from a closed PR and fails on an inaccessible PR', async () => {
  respond({ pullRequest: { closed: false } })
  respond({ pullRequest: { closed: true } })
  respond({ pullRequest: null })
  expect(await isPullRequestClosed(slug, 7, signal)).toBe(false)
  expect(await isPullRequestClosed(slug, 7, signal)).toBe(true)
  await expect(isPullRequestClosed(slug, 7, signal)).rejects.toThrow()
})

it('keeps synthetic Feishu text untrusted and deduplicates by chat and message identity', () => {
  const event = feishuShadowEvent('m:1', 'chat', 'untrusted text')
  expect(event).toEqual({
    source: 'builtin:feishu-stream',
    eventType: 'message',
    trusted: false,
    convKey: 'feishu:chat',
    dedupeKey: expect.any(String),
    payload: { messageId: 'm:1', chatId: 'chat', text: 'untrusted text' }
  })
  expect(feishuShadowEvent('m:1', 'chat', 'edited').dedupeKey).toBe(event.dedupeKey)
  expect(feishuShadowEvent('1', 'chat:m', 'untrusted text').dedupeKey).not.toBe(event.dedupeKey)
})
