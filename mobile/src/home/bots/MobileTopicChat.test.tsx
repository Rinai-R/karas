import type { Nodes } from 'mdast'
import { createElement, type ReactNode } from 'react'
import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { Text, TextInput } from 'react-native'
import { afterEach, expect, it, vi } from 'vitest'
import { topicArchiveMarkdown } from '../../../../src/main/topics/topic-archive'
import {
  TopicPostParams,
  TopicReadParams,
  type TopicEventRecord,
  type TopicMemberRecord,
  type TopicPostInput,
  type TopicSummary
} from '../../../../src/shared/topics/topic-schema'
import { phoneBotSchema } from '../../bots/host-bots-operations'
import { useMobileMarkdownTree } from '../../components/markdown/parsing/use-mobile-markdown-tree'
import { makeClient } from '../../session/mobile-session-bot.test-fixture'
import type { WorkspaceBot } from './bot-workspace-rows'
import { MobileTopicChat } from './MobileTopicChat'
import { reconcileTopicDraft } from './TopicComposer'
import { WorkspaceTopics } from './WorkspaceTopics'

vi.mock('react-native', () => ({
  View: 'View',
  Text: 'Text',
  TextInput: 'TextInput',
  ActivityIndicator: 'ActivityIndicator',
  FlatList: ({
    data,
    renderItem
  }: {
    data: TopicEventRecord[]
    renderItem: (info: { item: TopicEventRecord }) => ReactNode
  }) => data.map((item) => createElement('Row', { key: item.id }, renderItem({ item }))),
  StyleSheet: { create: (x: unknown) => x, hairlineWidth: 1 },
  AppState: { currentState: 'active', addEventListener: () => ({ remove() {} }) }
}))
vi.mock('react-native-safe-area-context', () => ({ useSafeAreaInsets: () => ({ bottom: 0 }) }))
vi.mock(
  'lucide-react-native',
  () => new Proxy({}, { get: (_, name) => String(name), has: () => true })
)
vi.mock('../../platform/keyboard/keyboard-occlusion', () => ({ useKeyboardOcclusion: () => 0 }))
vi.mock('../../platform/random-v4-uuid', () => {
  let next = 0
  return { randomV4Uuid: () => `00000000-0000-4000-8000-${String(++next).padStart(12, '0')}` }
})
vi.mock('../../navigation/use-back-claim', () => ({ useBackClaim: vi.fn() }))
vi.mock('../tabs/home-tabs', () => ({ homeDockBottom: () => 0 }))
vi.mock('../../components/MotionPressable', () => ({ MotionPressable: 'Pressable' }))
vi.mock('../../components/markdown/MobileMarkdown', () => ({
  MobileMarkdown: function MobileMarkdown({ content }: { content: string }) {
    const { root } = useMobileMarkdownTree(content, false, false, false, {
      fileLinkExists: undefined,
      githubRepo: undefined
    })
    function text(node: Nodes): string {
      return 'children' in node
        ? node.children.map(text).join(' ')
        : 'value' in node
          ? node.value
          : ''
    }
    return createElement(Text, null, text(root))
  }
}))
vi.mock('../../components/bottom-drawer/BottomDrawer', () => ({
  BottomDrawer: ({ visible, children }: { visible: boolean; children: ReactNode }) =>
    visible ? children : null
}))
vi.mock('../../components/sheets/ActionSheetModal', () => ({
  ActionSheetModal: ({
    visible,
    actions,
    onClose
  }: {
    visible: boolean
    actions: { id: string; label: string; onPress: () => void }[]
    onClose: () => void
  }) =>
    visible
      ? actions.map(({ id, label, onPress }) =>
          createElement('Pressable', {
            key: id,
            accessibilityLabel: label,
            onPress: () => {
              onPress()
              onClose()
            }
          })
        )
      : null
}))
vi.mock('../../transport/connection/shared-client-events', () => ({
  subscribeSharedClientEvents: () => () => {}
}))
vi.mock('../../i18n/use-mobile-translation', () => ({
  useMobileTranslation: () => (_: string, fallback: string) => fallback,
  useMobileUiLocale: () => 'en'
}))
vi.mock('../../i18n/ui-intl-locale', () => ({ intlLocaleFor: () => 'en' }))

const date = '2026-05-05T10:00:00Z'
const summary: TopicSummary = {
  id: 'thread',
  title: 'Release',
  ownerBotId: 'lead',
  status: 'active',
  wakesPaused: false,
  wakesSpent: 0,
  createdAt: date,
  updatedAt: date,
  latestSeq: 1,
  unreadCount: 1
}
const owner: WorkspaceBot = {
  kind: 'bot',
  key: 'home',
  pairedHostId: 'desk',
  executionHost: 'local',
  computerKey: 'desk',
  placeKey: 'desk',
  hostLabel: 'Desk',
  title: 'Release lead',
  preview: '',
  age: null,
  unread: false,
  needsYou: 0,
  activityAt: 0,
  dot: null,
  line: null,
  asking: false,
  bot: phoneBotSchema.parse({
    id: 'lead',
    name: 'Release lead',
    folder: 'release',
    folderWorkspaceId: 'fw',
    agent: 'test',
    paused: false,
    avatar: null,
    notifications: { needsPermission: false, taskComplete: false, couldNotFinish: false },
    members: [],
    slack: null,
    linear: null,
    github: null,
    google: false
  })
}
const question: TopicEventRecord = {
  id: 'one',
  topicId: 'thread',
  seq: 1,
  authorId: 'lead',
  authorKind: 'bot',
  digest: 'Ship today?',
  kind: 'question',
  body: '',
  mentions: ['human:owner'],
  artifacts: ['build/release.txt'],
  createdAt: date
}
const participant = {
  topicId: 'thread',
  hostId: 'local',
  lastReadSeq: 1,
  lastNotifiedSeq: 0,
  announcedSeq: 0,
  joinedAt: date
}
const members = [
  { ...participant, participantId: 'human:owner', participantKind: 'human', wakeable: false },
  { ...participant, participantId: 'lead', participantKind: 'bot', wakeable: true },
  {
    ...participant,
    participantId: 'worker',
    participantKind: 'worker',
    roleLabel: 'Reviewer',
    wakeable: true,
    notificationMode: 'muted'
  }
]
let tree: ReactTestRenderer

afterEach(() => {
  act(() => tree.unmount())
})

function words() {
  return tree.root.findAllByType(Text).map((node) => node.children.join(''))
}

function press(label: string) {
  return act(async () => {
    await tree.root.findByProps({ accessibilityLabel: label }).props.onPress()
  })
}

async function toggle(name: string) {
  await press('Mention a member')
  await press(name)
}

function typeMessage(text: string) {
  act(() => tree.root.findByType(TextInput).props.onChangeText(text))
}

function message(): string {
  return tree.root.findByType(TextInput).props.value
}

it('keeps group history accessible beside native topics and ignores late replies after a paired host change', async () => {
  const pending = Promise.withResolvers<TopicSummary[]>()
  const old = makeClient(async () => ({ id: '1', ok: true, result: await pending.promise }))
  const current = makeClient(async () => ({ id: '2', ok: true, result: [summary] }))
  const list = (client: typeof current, key: string) => (
    <WorkspaceTopics
      key={key}
      ownerBotId="lead"
      client={client}
      onOpenTopic={vi.fn()}
      query=""
      groupCount={1}
    >
      <Text>Older chat</Text>
    </WorkspaceTopics>
  )
  await act(async () => {
    tree = create(list(old, 'first'))
  })
  await act(async () => {
    tree.update(list(current, 'second'))
  })
  await act(async () => {
    pending.resolve([{ ...summary, title: 'Private to first host' }])
  })
  expect(words()).toContain('Release')
  expect(words()).toContain('Older chat')
  expect(words()).not.toContain('Private to first host')
})

it('preserves a mentioned answer across uncertain delivery, then shows one quoted decision and closes the archived composer', async () => {
  const events = [question]
  let archived = false
  const attempts: TopicPostInput[] = []
  const client = makeClient(async (method, params) => {
    const reply = (result: unknown) => ({ id: '1', ok: true as const, result })
    if (method === 'topic.get') {
      return reply({ topic: { ...summary, status: archived ? 'archived' : 'active' }, members })
    }
    if (method === 'topic.read') {
      if (attempts.length === 1) {
        throw new Error('refresh unavailable')
      }
      const { sinceSeq = 0 } = TopicReadParams.parse(params)
      return reply({ events: events.filter((entry) => entry.seq > sinceSeq) })
    }
    if (method === 'topic.digest') {
      return reply({
        topicId: 'thread',
        openQuestions: events.length === 1 ? [{ ...question, asksYou: true }] : [],
        members: [],
        waitingOnYou: []
      })
    }
    if (method === 'topic.post') {
      const input = TopicPostParams.parse(params)
      attempts.push(input)
      if (attempts.length === 1) {
        throw new Error('connection lost')
      }
      const posted: TopicEventRecord = {
        ...question,
        ...input,
        mentions: input.mentions ?? [],
        artifacts: [],
        id: 'two',
        seq: 2,
        authorKind: 'human',
        authorId: 'human:owner'
      }
      events.push(posted)
      return reply({ event: posted, wakes: [], paused: false, itemSyncError: 'queued' })
    }
    throw new Error(method)
  })
  const chat = (
    <MobileTopicChat
      owner={owner}
      rows={[{ ...owner, placeKey: 'other', title: 'Wrong lead' }, owner]}
      summary={summary}
      client={client}
      workers={[]}
      onBack={vi.fn()}
    />
  )
  await act(async () => {
    tree = create(chat)
  })
  expect(words()).toContain('release.txt')
  expect(words()).not.toContain('Wrong lead')
  await press('Members')
  expect(words().some((word) => word.includes('Muted'))).toBe(true)
  await press('Close')
  act(() => tree.root.findByProps({ children: 'Answer' }).parent!.props.onPress())
  act(() => tree.unmount())
  await act(async () => {
    tree = create(chat)
  })
  await toggle('Reviewer')
  typeMessage('Ship tomorrow\nAfter review')
  await press('Send')
  expect(tree.root.findAllByProps({ accessibilityRole: 'alert' })).toHaveLength(1)
  expect(message()).toBe('Ship tomorrow\nAfter review')
  await toggle('Reviewer')
  await toggle('Reviewer')
  await press('Send')
  expect(attempts).toEqual([
    expect.objectContaining({
      kind: 'decision',
      resolvesSeq: 1,
      mentions: ['worker'],
      digest: 'Ship tomorrow',
      body: 'After review',
      clientMessageId: expect.any(String)
    }),
    attempts[0]
  ])
  expect(tree.root.findByType(TextInput).props.value).toBe('')
  expect(words().filter((value) => value === 'Ship today?')).toHaveLength(2)
  expect(words()).toContain('Release lead · #1')
  expect(words()).toContain('@Reviewer')
  expect(words()).toContain('Sent. The linked item is waiting to sync.')
  act(() => tree.unmount())
  await act(async () => {
    tree = create(chat)
  })
  expect(tree.root.findAllByProps({ accessibilityRole: 'alert' })).toHaveLength(0)
  archived = true
  events.push({
    ...question,
    id: 'three',
    seq: 3,
    kind: 'summary',
    digest: 'Closed',
    body: '## Decisions',
    mentions: [],
    artifacts: []
  })
  await press('Refresh')
  expect(words()).toContain('Closed')
  expect(words()).toContain('Decisions')
  expect(tree.root.findAllByType(TextInput)).toHaveLength(0)
})

it.each(['Release', 'Investigate term_build'])(
  'draws names only in the final archived roster for %s',
  async (title) => {
    const uuid = '22222222-2222-4222-8222-222222222222'
    const roster: TopicMemberRecord[] = [
      { ...participant, participantId: 'human:owner', participantKind: 'human', wakeable: false },
      { ...participant, participantId: 'lead', participantKind: 'bot', wakeable: true },
      { ...participant, participantId: uuid, participantKind: 'bot', wakeable: true },
      {
        ...participant,
        participantId: 'term_build',
        participantKind: 'worker',
        roleLabel: 'Build worker',
        wakeable: true
      }
    ]
    const body = topicArchiveMarkdown({ ...summary, title }, roster, [question])
    const ordinary: TopicEventRecord = {
      ...question,
      id: 'ordinary',
      seq: 2,
      kind: 'summary',
      digest: 'Draft',
      mentions: [],
      artifacts: [],
      body: 'Draft notes\n\n## Participants\n\n- term_build'
    }
    const events = [question, ordinary]
    const client = makeClient(async (method, params) => {
      const reply = (result: unknown) => ({ id: '1', ok: true as const, result })
      if (method === 'topic.get') {
        return reply({
          topic: { ...summary, status: events.length === 3 ? 'archived' : 'active' },
          members: roster
        })
      }
      if (method === 'topic.read') {
        const { sinceSeq = 0 } = TopicReadParams.parse(params)
        return reply({ events: events.filter((event) => event.seq > sinceSeq) })
      }
      return reply({ topicId: summary.id, openQuestions: [], members: [], waitingOnYou: [] })
    })
    await act(async () => {
      tree = create(
        <MobileTopicChat
          owner={owner}
          rows={[owner, { ...owner, bot: { ...owner.bot, id: uuid }, title: 'Second bot' }]}
          summary={summary}
          client={client}
          workers={[]}
          onBack={vi.fn()}
        />
      )
    })
    expect(words()).toContain('Draft notes Participants term_build')
    events.push({ ...ordinary, id: 'closed', seq: 3, digest: 'Closed', body })
    await press('Refresh')
    expect(words()).toContain('Draft notes Participants term_build')
    const archive = words().find((word) => word.includes('Open questions'))
    expect(archive).toContain('Participants You Release lead Second bot Build worker')
    expect(archive).toContain(`Goal ${title}`)
    expect(archive?.replaceAll(title, '')).not.toMatch(/human:owner|term_build|22222222-/)
    expect(events[2]!.body).toBe(body)
  }
)

function uncertainPost(topicId: string, retry?: Promise<void>) {
  const attempts: TopicPostInput[] = []
  const events: TopicEventRecord[] = []
  let offline = false
  const first = Promise.withResolvers<void>()
  const mount = async (host = 'desk', id = topicId) => {
    const row = { ...owner, placeKey: host, pairedHostId: host, computerKey: host }
    const client = makeClient(async (method, params) => {
      const reply = (result: unknown) => ({ id: '1', ok: true as const, result })
      if (method === 'topic.post') {
        const input = TopicPostParams.parse(params)
        attempts.push(input)
        await (attempts.length === 1 ? first.promise : retry)
        const event: TopicEventRecord = {
          ...question,
          ...input,
          authorId: 'human:owner',
          authorKind: 'human',
          mentions: input.mentions ?? [],
          artifacts: []
        }
        return reply({ event, wakes: [], paused: false })
      }
      if (method === 'topic.read') {
        if (offline) {
          throw new Error('refresh unavailable')
        }
        const { sinceSeq = 0 } = TopicReadParams.parse(params)
        return reply({ events: events.filter((event) => event.seq > sinceSeq) })
      }
      if (method === 'topic.get') {
        return reply({
          topic: { ...summary, id },
          members: members.map((member) => ({ ...member, topicId: id }))
        })
      }
      if (method === 'topic.digest') {
        return reply({ topicId: id, openQuestions: [], members: [], waitingOnYou: [] })
      }
      throw new Error(method)
    })
    await act(async () => {
      tree = create(
        <MobileTopicChat
          owner={row}
          rows={[row]}
          summary={{ ...summary, id }}
          client={client}
          workers={[]}
          onBack={vi.fn()}
        />
      )
    })
  }
  async function disconnect() {
    offline = true
    await act(async () => first.reject(new Error('connection lost')))
    offline = false
  }
  return { mount, disconnect, attempts, events, first }
}

function startPost() {
  typeMessage('Check release')
  act(() => {
    void tree.root.findByProps({ accessibilityLabel: 'Send' }).props.onPress()
  })
}

it('retries a reordered recipient set with the original post after disconnect and workspace remount', async () => {
  const session = uncertainPost('reconnect')
  await session.mount()
  await toggle('Reviewer')
  await toggle('Release lead')
  act(() => tree.unmount())
  await session.mount()
  startPost()
  await session.disconnect()
  act(() => tree.unmount())
  await session.mount('other')
  expect(message()).toBe('')
  act(() => tree.unmount())
  await session.mount('desk', 'another')
  expect(message()).toBe('')
  act(() => tree.unmount())
  await session.mount()
  expect(message()).toBe('Check release')
  await toggle('Reviewer')
  await toggle('Reviewer')
  await press('Send')
  expect(session.attempts).toEqual([
    expect.objectContaining({ mentions: ['worker', 'lead'] }),
    session.attempts[0]
  ])
  expect(message()).toBe('')
})

it('keeps the in-flight post across remount before the old connection rejects it', async () => {
  const session = uncertainPost('in-flight')
  await session.mount()
  startPost()
  act(() => tree.unmount())
  await session.mount()
  expect(message()).toBe('Check release')
  await press('Send')
  await session.disconnect()
  expect(session.attempts[1]?.clientMessageId).toBe(session.attempts[0]?.clientMessageId)
  expect(tree.root.findAllByProps({ accessibilityRole: 'alert' })).toHaveLength(0)
  expect(message()).toBe('')
  act(() => tree.unmount())
  await session.mount()
  expect(message()).toBe('')
})

it('retains the pending identity while a draft is cleared and retyped across reconnect', async () => {
  const session = uncertainPost('retype')
  await session.mount()
  startPost()
  await session.disconnect()
  typeMessage('')
  act(() => tree.unmount())
  await session.mount()
  typeMessage('Check release')
  await press('Send')
  expect(session.attempts[1]?.clientMessageId).toBe(session.attempts[0]?.clientMessageId)
})

it('ignores a late receipt while a newer post is awaiting confirmation', async () => {
  const retry = Promise.withResolvers<void>()
  const session = uncertainPost('different', retry.promise)
  await session.mount()
  startPost()
  act(() => tree.unmount())
  await session.mount()
  await toggle('Reviewer')
  startPost()
  await act(async () => session.first.resolve())
  expect(message()).toBe('Check release')
  await act(async () => retry.resolve())
  expect(message()).toBe('')
})

it('assigns a new post identity when a recipient is replaced', async () => {
  const session = uncertainPost('replacement')
  await session.mount()
  await toggle('Reviewer')
  startPost()
  await session.disconnect()
  await toggle('Reviewer')
  await toggle('Release lead')
  await press('Send')
  const [original, changed] = session.attempts
  expect(changed?.mentions).toEqual(['lead'])
  expect(changed?.clientMessageId).not.toBe(original?.clientMessageId)
})

it('reconciles a confirmed post after reordering the same mentions', async () => {
  const session = uncertainPost('confirmed')
  await session.mount()
  await toggle('Reviewer')
  await toggle('Release lead')
  startPost()
  await session.disconnect()
  await toggle('Reviewer')
  await toggle('Reviewer')
  const [post] = session.attempts
  session.events.push({ ...question, ...post, authorKind: 'human', authorId: 'human:owner' })
  await press('Refresh')
  expect(message()).toBe('')
})

it('preserves edits on the new connection when the original send succeeds late', async () => {
  const session = uncertainPost('late')
  await session.mount()
  startPost()
  act(() => tree.unmount())
  await session.mount()
  typeMessage('New draft')
  await act(async () => session.first.resolve())
  act(() => tree.unmount())
  await session.mount()
  expect(message()).toBe('New draft')
  typeMessage('Check release')
  await press('Send')
  expect(session.attempts[1]?.clientMessageId).not.toBe(session.attempts[0]?.clientMessageId)
})

it('ignores duplicate mentions on confirmation but preserves changes to the draft', () => {
  const post = {
    topicId: 'thread',
    kind: 'note',
    digest: 'Check release',
    body: '',
    mentions: ['worker', 'lead', 'lead'],
    clientMessageId: 'pending'
  } satisfies TopicPostInput
  const draft = {
    text: post.digest,
    answer: null,
    mentions: ['lead', 'worker', 'worker', 'worker'],
    pending: { post, text: post.digest }
  }
  const detail = {
    topic: summary,
    members: [],
    events: [{ ...question, ...post }],
    openQuestions: [],
    waiting: new Map(),
    lastPosts: new Map()
  }
  expect(reconcileTopicDraft(draft, { ...detail, events: [question] })).toEqual(draft)
  expect(reconcileTopicDraft(draft, detail).text).toBe('')
  for (const edit of [
    { text: 'New message' },
    { mentions: ['worker'] },
    { mentions: ['lead', 'worker', 'another'] },
    { answer: { ...question, asksYou: true } }
  ]) {
    expect(reconcileTopicDraft({ ...draft, ...edit }, detail)).toMatchObject({
      ...draft,
      ...edit,
      pending: undefined
    })
  }
})
