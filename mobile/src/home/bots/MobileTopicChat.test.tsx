import { createElement, type ReactNode } from 'react'
import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { Text, TextInput } from 'react-native'
import { afterEach, expect, it, vi } from 'vitest'
import {
  TopicPostParams,
  TopicReadParams,
  type TopicEventRecord,
  type TopicPostInput,
  type TopicSummary
} from '../../../../src/shared/topics/topic-schema'
import { phoneBotSchema } from '../../bots/host-bots-operations'
import { makeClient } from '../../session/mobile-session-bot.test-fixture'
import type { WorkspaceBot } from './bot-workspace-rows'
import { MobileTopicChat } from './MobileTopicChat'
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
vi.mock('../../platform/random-secure-bytes', () => ({
  randomSecureBytes: (size: number) => new Uint8Array(size)
}))
vi.mock('../../navigation/use-back-claim', () => ({ useBackClaim: vi.fn() }))
vi.mock('../tabs/home-tabs', () => ({ homeDockBottom: () => 0 }))
vi.mock('../../components/MotionPressable', () => ({ MotionPressable: 'Pressable' }))
vi.mock('../../components/markdown/MobileMarkdown', () => ({
  MobileMarkdown: ({ content }: { content: string }) => content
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
  await act(async () => {
    tree = create(
      <MobileTopicChat
        owner={owner}
        rows={[{ ...owner, placeKey: 'other', title: 'Wrong lead' }, owner]}
        summary={summary}
        client={client}
        workers={[]}
        onBack={vi.fn()}
      />
    )
  })
  const press = (label: string) =>
    act(async () => {
      await tree.root.findByProps({ accessibilityLabel: label }).props.onPress()
    })
  expect(words()).toContain('release.txt')
  expect(words()).not.toContain('Wrong lead')
  await press('Members')
  expect(words().some((word) => word.includes('Muted'))).toBe(true)
  await press('Close')
  act(() => tree.root.findByProps({ children: 'Answer' }).parent!.props.onPress())
  await press('Mention a member')
  await press('Reviewer')
  act(() => tree.root.findByType(TextInput).props.onChangeText('Ship tomorrow\nAfter review'))
  await press('Send')
  expect(tree.root.findByType(TextInput).props.value).toBe('Ship tomorrow\nAfter review')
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
  expect(tree.root.findAllByType(TextInput)).toHaveLength(0)
})
