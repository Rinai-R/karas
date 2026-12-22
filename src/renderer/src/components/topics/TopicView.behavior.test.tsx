// @vitest-environment happy-dom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type {
  TopicDigest,
  TopicEventRecord,
  TopicGetResult,
  TopicMemberRecord,
  TopicPostResult,
  TopicRecord
} from '../../../../shared/topics/topic-schema'
import type { Bot } from '../../../../shared/bot-types'
import { emitBotsChangedWindowEvent } from '@/lib/bots-changed-window-event'
import { makeBot } from '../automations/automations-page-fixtures'

const mocks = vi.hoisted(() => ({
  getTopic: vi.fn(),
  readTopicEvents: vi.fn(),
  getTopicDigest: vi.fn(),
  postTopicEvent: vi.fn(),
  archiveTopic: vi.fn(),
  toastError: vi.fn(),
  openBotHomeTab: vi.fn().mockResolvedValue(undefined),
  openBotHomeTabById: vi.fn().mockResolvedValue(undefined),
  openOrchestrationDispatch: vi.fn().mockResolvedValue(undefined)
}))

vi.mock('@/lib/topic-rpc', () => ({
  getTopic: mocks.getTopic,
  readTopicEvents: mocks.readTopicEvents,
  getTopicDigest: mocks.getTopicDigest,
  postTopicEvent: mocks.postTopicEvent,
  archiveTopic: mocks.archiveTopic
}))

vi.mock('sonner', () => ({
  toast: { error: mocks.toastError, warning: vi.fn(), success: vi.fn() }
}))

vi.mock('@/lib/bot-catalog', () => ({
  useHostBots: () => [],
  openBotHomeTab: mocks.openBotHomeTab,
  openBotHomeTabById: mocks.openBotHomeTabById
}))

vi.mock('@/lib/agent-session/open/open-agent-message-sender', () => ({
  openOrchestrationDispatch: mocks.openOrchestrationDispatch
}))

import { TopicPaneContainer } from './TopicPaneContainer'
import { TopicView } from './TopicView'
import {
  canHostLocalBotTopics,
  openTopicMemberSession,
  resolveTopicParticipantName
} from './topic-participant-utils'

const NOW = '2026-12-18T00:00:00Z'

function makeTopic(id: string, title: string): TopicRecord {
  return {
    id,
    ownerBotId: 'bot-uuid-1',
    title,
    status: 'active',
    wakesSpent: 0,
    wakesPaused: false,
    createdAt: NOW,
    updatedAt: NOW
  }
}

function makeMember(
  topicId: string,
  participantId: string,
  participantKind: TopicMemberRecord['participantKind'],
  hostId = 'local',
  roleLabel?: string
): TopicMemberRecord {
  return {
    topicId,
    participantKind,
    hostId,
    participantId,
    ...(roleLabel ? { roleLabel } : {}),
    wakeable: participantKind !== 'human',
    lastReadSeq: 0,
    lastNotifiedSeq: 0,
    announcedSeq: 0,
    joinedAt: NOW
  }
}

function makeEvent(
  topicId: string,
  seq: number,
  authorKind: TopicEventRecord['authorKind'],
  authorId: string,
  kind: TopicEventRecord['kind'],
  digest: string
): TopicEventRecord {
  return {
    id: `tev_${topicId}_${seq}`,
    topicId,
    seq,
    authorKind,
    authorId,
    kind,
    digest,
    body: '',
    mentions: [],
    artifacts: [],
    createdAt: NOW
  }
}

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  cleanup()
})

describe('topic-participant-utils', () => {
  it('resolves human, bot display names, and role labels, and restricts local topics to local host', async () => {
    const members = new Map<string, TopicMemberRecord>([
      ['bot-uuid-1', makeMember('t1', 'bot-uuid-1', 'bot')],
      ['worker-1', makeMember('t1', 'worker-1', 'worker', 'local', 'Linux E2E')]
    ])
    const botNames = new Map<string, Pick<Bot, 'name'>>([['bot-uuid-1', { name: 'Release Lead' }]])
    const emptyBots = new Map<string, Bot>()

    expect(resolveTopicParticipantName('human:owner', 'human', members, botNames)).toBe('You')
    expect(resolveTopicParticipantName('bot-uuid-1', 'bot', members, botNames)).toBe('Release Lead')
    expect(resolveTopicParticipantName('worker-1', 'worker', members, botNames)).toBe('Linux E2E')
    expect(canHostLocalBotTopics('local')).toBe(true)
    expect(canHostLocalBotTopics('runtime:linux-box')).toBe(false)
    expect(canHostLocalBotTopics('ssh:dev-box')).toBe(false)

    await openTopicMemberSession(members.get('bot-uuid-1')!, 'Release Lead', emptyBots)
    expect(mocks.openBotHomeTabById).toHaveBeenCalledWith({ hostId: 'local', id: 'bot-uuid-1' })
    await openTopicMemberSession(members.get('worker-1')!, 'Linux E2E', emptyBots)
    expect(mocks.openOrchestrationDispatch).toHaveBeenCalledWith('worker-1', 'Linux E2E', {
      kind: 'local'
    })
    // Remote and human members are not opened locally.
    await openTopicMemberSession(
      makeMember('t1', 'w-remote', 'worker', 'linux-ci'),
      'Remote',
      emptyBots
    )
    expect(mocks.openOrchestrationDispatch).toHaveBeenCalledTimes(1)
  })
})

describe('Topic archive Markdown', () => {
  const topic: TopicRecord = { ...makeTopic('t1', 'Release'), status: 'archived' }
  const members = [
    makeMember('t1', 'human:owner', 'human'),
    makeMember('t1', topic.ownerBotId, 'bot'),
    makeMember('t1', 'term_build', 'worker', 'runtime:build', 'Build_worker')
  ]
  const bots = [makeBot({ id: topic.ownerBotId, name: 'Release team' })]
  const archive = makeEvent('t1', 3, 'human', 'human:owner', 'summary', 'Topic archived')
  archive.body = [
    '# Release',
    '## Goal',
    'Release',
    '## Closing note',
    '\\## Decisions',
    '## Decisions',
    '- #1 Go? → #2 Yes',
    '## Artifacts',
    '- #2 Build · out/release\\_notes.md',
    '## Open questions',
    'None',
    '## Participants',
    '- human:owner · local\n- bot-uuid-1 · local\n- Build\\_worker · term\\_build · runtime:build'
  ].join('\n\n')

  it('formats the saved archive with readable names and no active participant markup', () => {
    const { container } = render(
      <TopicView topic={topic} members={members} events={[archive]} bots={bots} />
    )
    for (const surface of [
      container.querySelector('[data-slot="topic-event-row"]')!,
      screen.getByLabelText('Archived Markdown')
    ]) {
      expect(surface.querySelector('h1')?.textContent).toBe('Release')
      expect([...surface.querySelectorAll('h2')].map((el) => el.textContent)).toEqual([
        'Goal',
        'Closing note',
        'Decisions',
        'Artifacts',
        'Open questions',
        'Participants'
      ])
      expect(surface.textContent).toContain('out/release_notes.md')
      expect(surface.textContent).not.toMatch(/human:owner|bot-uuid-1|term\\?_build/)
      const rows = [...surface.querySelectorAll('li')].map((row) => row.textContent)
      expect(rows).toEqual(expect.arrayContaining(['You', 'Release team', 'Build_worker']))
    }
  })

  it('hides unavailable member UUIDs and keeps archived links and images inert', () => {
    const bot = '7f549320-9f4f-4cbf-8556-bc955579c9cd'
    const worker = 'ef6ac188-0610-48c3-8466-398c17e04aac'
    const roster = [makeMember('t1', bot, 'bot'), makeMember('t1', worker, 'worker')]
    const body = archive.body.replace(
      '\\## Decisions',
      '![image](https://example.org) [link](https://example.org) <img src="bad">'
    )
    const { container } = render(
      <TopicView topic={topic} members={roster} events={[{ ...archive, body }]} />
    )
    for (const surface of [
      container.querySelector('[data-slot="topic-event-row"]')!,
      screen.getByLabelText('Archived Markdown')
    ]) {
      expect(surface.querySelector('img, a')).toBeNull()
      expect(surface.textContent).not.toContain('<img')
      expect(surface.textContent).not.toContain(bot)
      expect(surface.textContent).not.toContain(worker)
      expect(surface.textContent).toContain('Bot 7f5493')
      expect(surface.textContent).toContain('Worker ef6ac1')
    }
  })

  it('copies escaped participant names without replacing identifiers elsewhere', () => {
    let clipboard = ''
    vi.stubGlobal('api', {
      ui: {
        writeClipboardText: async (text: string) => {
          clipboard = text
        }
      }
    })
    try {
      const named = makeBot({ id: topic.ownerBotId, name: '1. ![logo](https://example.org)' })
      const body = archive.body.replace('out/', 'term\\_build/')
      render(
        <TopicView topic={topic} members={members} events={[{ ...archive, body }]} bots={[named]} />
      )
      fireEvent.click(screen.getByRole('button', { name: 'Copy Markdown' }))
      expect(clipboard).toContain('term\\_build/release\\_notes.md')
      expect(clipboard.split('## Participants\n\n').at(-1)).toBe(
        '- You\n- 1\\. !\\[logo\\](https://example.org)\n- Build\\_worker'
      )
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('leaves ordinary summaries literal even if they resemble an archive', () => {
    const other = {
      ...archive,
      id: 'ordinary',
      seq: 1,
      body: '# Report\n\n![x](https://example.org)'
    }
    const { container, rerender } = render(
      <TopicView topic={{ ...topic, status: 'active' }} members={members} events={[archive]} />
    )
    expect(container.querySelector('h1')).toBeNull()
    expect(screen.queryByLabelText('Archived Markdown')).toBeNull()
    rerender(<TopicView topic={topic} members={members} events={[other, archive]} bots={bots} />)
    const first = container.querySelector('[data-slot="topic-event-row"]')!
    expect(first.textContent).toContain(other.body)
    expect(first.querySelector('h1, img')).toBeNull()
    rerender(<TopicView topic={topic} members={members} events={[other]} />)
    expect(container.querySelector('[data-slot="topic-event-row"]')?.textContent).toContain(
      other.body
    )
    expect(screen.queryByLabelText('Archived Markdown')).toBeNull()
    rerender(<TopicView topic={topic} members={members} events={[{ ...archive, kind: 'note' }]} />)
    expect(screen.queryByLabelText('Archived Markdown')).toBeNull()
    rerender(<TopicView topic={topic} members={members} events={[]} />)
    expect(screen.getByText('This topic was archived with no posts.')).toBeTruthy()
    expect(screen.queryByLabelText('Archived Markdown')).toBeNull()
  })
})

describe('TopicView narrow drawer and scroll behavior', () => {
  it('opens overview as an overlay drawer on narrow panes (<768px) when toggled', () => {
    const originalClientWidth = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      'clientWidth'
    )
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', {
      configurable: true,
      get: () => 560
    })
    try {
      const topic = makeTopic('t1', 'Narrow Test')
      const members = [makeMember('t1', 'bot-uuid-1', 'bot', 'local', 'Release Lead')]
      const { container } = render(<TopicView topic={topic} members={members} events={[]} />)

      expect(container.querySelector('[data-slot="topic-overview-drawer"]')).toBeNull()
      const toggle = screen.getByLabelText('Show overview panel')
      expect(toggle.getAttribute('aria-pressed')).toBe('false')

      fireEvent.click(toggle)
      const drawer = container.querySelector('[data-slot="topic-overview-drawer"]')
      expect(drawer).not.toBeNull()
      expect(screen.getByLabelText('Hide overview panel').getAttribute('aria-pressed')).toBe('true')

      // Clicking the backdrop dismisses the drawer.
      fireEvent.click(drawer!)
      expect(container.querySelector('[data-slot="topic-overview-drawer"]')).toBeNull()
    } finally {
      if (originalClientWidth) {
        Object.defineProperty(HTMLElement.prototype, 'clientWidth', originalClientWidth)
      }
    }
  })

  it('does not yank scrollTop when user scrolled up and an agent posts, but scrolls on owner post', () => {
    const topic = makeTopic('t1', 'Scroll Test')
    const members = [
      makeMember('t1', 'human:owner', 'human'),
      makeMember('t1', 'worker-1', 'worker', 'local', 'Linux E2E')
    ]
    const ev1 = makeEvent('t1', 1, 'worker', 'worker-1', 'note', 'First')
    const { container, rerender } = render(
      <TopicView topic={topic} members={members} events={[ev1]} />
    )
    const stream = container.querySelector<HTMLDivElement>('[data-slot="topic-event-stream"]')!
    Object.defineProperty(stream, 'scrollHeight', { configurable: true, value: 1000 })
    Object.defineProperty(stream, 'clientHeight', { configurable: true, value: 400 })
    stream.scrollTop = 100
    fireEvent.scroll(stream)

    // Incoming agent post while reading earlier messages must keep scrollTop at 100.
    const ev2 = makeEvent('t1', 2, 'worker', 'worker-1', 'note', 'Second')
    rerender(<TopicView topic={topic} members={members} events={[ev1, ev2]} />)
    expect(stream.scrollTop).toBe(100)

    // Person's own post brings them back to the bottom.
    const ev3 = makeEvent('t1', 3, 'human', 'human:owner', 'note', 'My reply')
    rerender(<TopicView topic={topic} members={members} events={[ev1, ev2, ev3]} />)
    expect(stream.scrollTop).toBe(1000)
  })
})

describe('TopicPaneContainer state and error handling', () => {
  it('keeps a rejected draft and uses the refreshed budget including concurrent wakes on success', async () => {
    const topic = makeTopic('t1', 'Release 1.5')
    const members = [
      makeMember('t1', 'human:owner', 'human'),
      makeMember('t1', 'bot-uuid-1', 'bot', 'local', 'Release Lead'),
      makeMember('t1', 'worker-1', 'worker', 'local', 'Linux E2E')
    ]
    const detail: TopicGetResult = { topic, members }
    const digest: TopicDigest = {
      topicId: 't1',
      openQuestions: [],
      decisions: [],
      artifacts: [],
      members: [],
      waitingOnYou: []
    }
    mocks.getTopic
      .mockResolvedValueOnce(detail)
      .mockResolvedValue({ topic: { ...topic, wakesSpent: 3 }, members })
    mocks.readTopicEvents.mockResolvedValueOnce([])
    mocks.getTopicDigest.mockResolvedValue(digest)
    mocks.postTopicEvent.mockRejectedValueOnce(new Error('Question already decided'))

    render(<TopicPaneContainer topicId="t1" />)
    const box = await screen.findByLabelText<HTMLTextAreaElement>('Topic message')
    fireEvent.change(box, { target: { value: 'Ship it' } })
    fireEvent.click(screen.getByLabelText('Send'))

    await waitFor(() => expect(mocks.toastError).toHaveBeenCalledWith('Question already decided'))
    expect(box.value).toBe('Ship it')

    const postResult: TopicPostResult = {
      event: makeEvent('t1', 1, 'human', 'human:owner', 'note', 'Ship it'),
      wakes: [
        { participantId: 'bot-uuid-1', woken: true },
        { participantId: 'worker-1', woken: true }
      ],
      paused: false
    }
    mocks.readTopicEvents.mockResolvedValue([postResult.event])
    mocks.postTopicEvent.mockResolvedValueOnce(postResult)
    fireEvent.click(screen.getByLabelText('Send'))

    await waitFor(() => expect(box.value).toBe(''))
    expect(screen.getByText('Wakes 3/60')).toBeTruthy()
  })

  it('does not roll pending wakes or a new item status back when a pre-post item refresh finishes late', async () => {
    const topic = { ...makeTopic('t1', 'Release'), itemUid: 'job' }
    const member = makeMember('t1', 'bot-uuid-1', 'bot', 'local', 'Lead')
    const item = { uid: 'job', number: 7, title: 'Verify release', status: 'planned' }
    const old = { topic, members: [member], item }
    const late = Promise.withResolvers<TopicGetResult>()
    const sent = makeEvent('t1', 2, 'human', 'human:owner', 'note', 'Proceed')
    sent.mentions = [member.participantId]
    const reply = makeEvent('t1', 1, 'bot', member.participantId, 'note', 'Ready')
    mocks.getTopic
      .mockResolvedValueOnce(old)
      .mockReturnValueOnce(late.promise)
      .mockResolvedValue({
        topic,
        members: [{ ...member, pendingWake: { reason: 'offline', seq: 2 } }],
        item: { ...item, status: 'working' }
      })
    mocks.getTopicDigest.mockResolvedValue(null)
    mocks.readTopicEvents
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([])
      .mockResolvedValue([reply, sent])
    mocks.postTopicEvent.mockResolvedValueOnce({ event: sent, wakes: [], paused: false })
    const { container } = render(<TopicPaneContainer topicId="t1" />)
    const box = await screen.findByLabelText<HTMLTextAreaElement>('Topic message')
    act(() => emitBotsChangedWindowEvent('local', { kinds: ['items'], botIds: [topic.ownerBotId] }))
    fireEvent.keyDown(box, { key: '@' })
    fireEvent.keyDown(box, { key: 'Enter' })
    fireEvent.change(box, { target: { value: 'Proceed' } })
    fireEvent.click(screen.getByLabelText('Send'))
    await waitFor(() => expect(box.value).toBe(''))
    await act(async () => late.resolve(old))
    expect(
      container.querySelector('[data-slot="topic-item"] [data-status]')?.getAttribute('data-status')
    ).toBe('working')
    expect(screen.getByLabelText('Retry wake for Lead')).toBeTruthy()
    expect(screen.getByText('Ready')).toBeTruthy()
    expect(screen.getByText('Proceed')).toBeTruthy()
  })

  it('keeps a committed post when reading fails and recovers skipped events without clearing the next draft', async () => {
    const topic = makeTopic('t1', 'Release')
    const earlier = makeEvent('t1', 1, 'bot', 'bot-uuid-1', 'note', 'Tests passed')
    const sent = makeEvent('t1', 2, 'human', 'human:owner', 'note', 'Deploy')
    mocks.getTopic.mockResolvedValue({ topic, members: [] })
    mocks.getTopicDigest.mockResolvedValue(null)
    mocks.readTopicEvents
      .mockResolvedValueOnce([])
      .mockRejectedValueOnce(new Error('Read interrupted'))
      .mockImplementation(({ sinceSeq }: { sinceSeq: number }) =>
        Promise.resolve([earlier, sent].filter((event) => event.seq > sinceSeq))
      )
    mocks.postTopicEvent.mockResolvedValueOnce({
      event: sent,
      wakes: [],
      paused: false,
      itemSyncError: 'Sync delayed'
    })
    render(<TopicPaneContainer topicId="t1" />)
    const box = await screen.findByLabelText<HTMLTextAreaElement>('Topic message')
    fireEvent.change(box, { target: { value: 'Deploy' } })
    fireEvent.click(screen.getByLabelText('Send'))
    await screen.findByRole('alert')
    expect(screen.getByText('Deploy')).toBeTruthy()
    expect(box.value).toBe('')
    fireEvent.change(box, { target: { value: 'Check metrics' } })
    fireEvent.click(screen.getByRole('button', { name: 'Retry refresh' }))
    expect(await screen.findByText('Tests passed')).toBeTruthy()
    expect(screen.getAllByText('Deploy')).toHaveLength(1)
    expect(screen.getByLabelText<HTMLTextAreaElement>('Topic message').value).toBe('Check metrics')
  })

  it('ignores stale load results and resets resolvingQuestion/draft when switching topicId', async () => {
    const slowA = Promise.withResolvers<TopicGetResult | null>()
    const membersB = [makeMember('tB', 'bot-uuid-1', 'bot', 'local', 'Release Lead')]
    const qB = makeEvent('tB', 1, 'bot', 'bot-uuid-1', 'question', 'Question in B')
    const membersC = [makeMember('tC', 'bot-uuid-1', 'bot', 'local', 'Release Lead')]

    mocks.getTopic.mockImplementation(({ topicId }: { topicId: string }) => {
      if (topicId === 'tA') {
        return slowA.promise
      }
      if (topicId === 'tB') {
        return Promise.resolve({ topic: makeTopic('tB', 'Topic B'), members: membersB })
      }
      return Promise.resolve({ topic: makeTopic('tC', 'Topic C'), members: membersC })
    })
    mocks.readTopicEvents.mockImplementation(({ topicId }: { topicId: string }) =>
      Promise.resolve(topicId === 'tB' ? [qB] : [])
    )
    mocks.getTopicDigest.mockResolvedValue(null)

    const { rerender } = render(<TopicPaneContainer topicId="tA" />)
    rerender(<TopicPaneContainer topicId="tB" />)
    expect(await screen.findByText('Topic B')).toBeTruthy()

    // Late resolution from tA must not overwrite tB.
    await act(async () => {
      slowA.resolve({ topic: makeTopic('tA', 'Stale Topic A'), members: [] })
      await Promise.resolve()
    })
    expect(screen.getByText('Topic B')).toBeTruthy()
    expect(screen.queryByText('Stale Topic A')).toBeNull()

    // Start drafting a decision in tB, then switch to tC: draft and resolving banner must reset.
    fireEvent.click(screen.getByRole('button', { name: 'Decide' }))
    fireEvent.change(screen.getByLabelText('Topic message'), { target: { value: 'Draft in B' } })
    expect(screen.getByText('Deciding #1')).toBeTruthy()

    rerender(<TopicPaneContainer topicId="tC" />)
    expect(await screen.findByText('Topic C')).toBeTruthy()
    expect(screen.queryByText('Deciding #1')).toBeNull()
    expect(screen.getByLabelText<HTMLTextAreaElement>('Topic message').value).toBe('')
  })
})
