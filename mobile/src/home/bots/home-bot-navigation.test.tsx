import { router } from 'expo-router'
import { createElement, useState, type ReactElement } from 'react'
import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { afterEach, expect, it, vi } from 'vitest'
import { DEFAULT_BOT_SIDEBAR_VIEW } from '../../../../src/shared/bots/bot-sidebar-view'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../src/shared/execution-host/execution-host'
import { phoneBotSchema } from '../../bots/host-bots-operations'
import { HostProtocolGate } from '../../components/host-connection/HostProtocolGate'
import type { Translate } from '../../i18n/mobile-i18n'
import { getMobilePalette } from '../../theme/mobile-theme'
import { MobileHomeBotsTab } from '../tabs/MobileHomeBotsTab'
import { NEW_HOME_BOTS_SEARCH, type HomeBotsSearch } from '../tabs/MobileHomeBotsBottomBar'
import type { MobileHomeData } from '../use-mobile-home-data'
import { BotConversation, type ConversationBot } from './BotConversation'
import { botRow } from './home-bot-row-views'

vi.mock('expo-router', () => ({ router: { push: vi.fn() } }))
vi.mock('react-native', () => ({
  View: 'View',
  Text: 'Text',
  Pressable: 'Pressable',
  RefreshControl: 'RefreshControl',
  Animated: { ScrollView: 'ScrollView' },
  Keyboard: { dismiss() {} },
  Platform: { OS: 'ios', select: (options: Record<string, unknown>) => options.ios },
  StyleSheet: { create: (x: unknown) => x, hairlineWidth: 1 },
  AppState: { addEventListener: () => ({ remove() {} }) },
  Appearance: { getColorScheme: () => 'light', addChangeListener: () => ({ remove() {} }) },
  useColorScheme: () => 'light'
}))
vi.mock(
  'lucide-react-native',
  () => new Proxy({}, { get: (_, name) => String(name), has: () => true })
)
vi.mock('../../i18n/use-mobile-translation', () => ({ useMobileTranslation: () => t }))
vi.mock('../../components/MotionPressable', () => ({ MotionPressable: 'Pressable' }))
vi.mock('../../components/glass/GlassSurface', () => ({ GlassSurface: 'View' }))
vi.mock('../../components/host-connection/HostProtocolGate', () => ({
  HostProtocolGate: () => null
}))
vi.mock('../../components/sheets/ActionSheetModal', () => ({
  ActionSheetModal: ({
    visible,
    actions
  }: {
    visible: boolean
    actions: { label: string; onPress: () => void }[]
  }) =>
    visible
      ? actions.map(({ label, onPress }) =>
          createElement('Pressable', { key: label, accessibilityLabel: label, onPress })
        )
      : null
}))
vi.mock('../../components/bottom-drawer/BottomDrawer', () => ({ BottomDrawer: () => null }))
vi.mock('../../bots/MobileBotAvatar', () => ({ MobileBotAvatar: () => null }))
vi.mock('../../bots/use-open-bot-home', () => ({ botPlaceClient: vi.fn() }))
vi.mock('../../mobile-web-shell/MobileWebShellScreen', () => ({ MobileWebShellScreen: () => null }))
vi.mock('../../mobile-web-shell/routing/shell-screen-route', () => ({ shellScreenRoute: vi.fn() }))
vi.mock('../../platform/keyboard/keyboard-occlusion', () => ({
  useSoftKeyboard: () => ({ visible: false })
}))
vi.mock('../../bots/MobileBotsSectionHeader', () => ({ MobileBotsListEnd: () => null }))
vi.mock('../../components/list/ListGroup', () => ({
  ListGroup: 'View',
  SectionHeader: 'Text',
  LIST_LEADING_INSET: 0,
  LIST_LEADING_SLOT: 0,
  LIST_ROW_PADDING: 12
}))
vi.mock('../../components/feedback/MobileStateView', () => ({ MobileNoMatchState: 'NoMatch' }))
vi.mock('../../components/nav-bar/NavBarButton', () => ({ NavBarButton: 'Pressable' }))
vi.mock('../../components/nav-bar/PullDownMenu', () => ({ PullDownMenu: () => null }))
vi.mock('../../components/nav-bar/BottomSearchBar', () => ({ BottomSearchBar: () => null }))
vi.mock('../../components/nav-bar/SheetHeader', () => ({ SheetHeader: () => null }))
vi.mock('../../host-screen/workspace-options/workspace-option-rows', () => ({
  SwitchRow: () => null
}))
vi.mock('../../host-update-notice/HostUpdateNotice', () => ({ HostUpdateNotice: () => null }))
vi.mock('../../layout/responsive-layout', () => ({
  useResponsiveLayout: () => ({ isWideLayout: false })
}))
vi.mock('./use-home-new-group', () => ({ useHomeNewGroup: () => ({ available: false }) }))
vi.mock('./MobileSharedAgentRequestRows', () => ({
  useSharedAgentRequests: () => [],
  MobileSharedAgentRequestRows: () => null
}))
vi.mock('./MobileHomeBotRow', () => ({
  homeBotRowsNamingComputer: () => new Set(),
  MobileHomeBotRows: 'Bots'
}))
vi.mock('../MobileHomeAppMoveBanner', () => ({ MobileHomeAppMoveBanner: () => null }))
vi.mock('../MobileHomeAppUpdateCard', () => ({ MobileHomeAppUpdateCard: () => null }))
vi.mock('../MobileHomeSectionHeading', () => ({ MobileHomeSectionHeading: () => null }))
vi.mock('../tabs/MobileHomeTabEmpty', () => ({ MobileHomeTabEmpty: () => null }))
vi.mock('../tabs/MobileHomeTabHeader', () => ({
  MobileHomeTabHeader: () => null,
  useMobileHomeTabTitle: () => ({})
}))

const t: Translate = (_, fallback, options) => fallback.replace('{{count}}', String(options?.count))
const bot = phoneBotSchema.parse({
  id: 'bot',
  name: 'Review',
  folder: 'review',
  folderWorkspaceId: 'fw',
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

function row({ items = 0, access = false, working = 0, permission = 0 } = {}) {
  const result = botRow(
    {
      pairedHostId: 'mac',
      hostLabel: 'Mac',
      executionHost: LOCAL_EXECUTION_HOST_ID,
      computerKey: 'mac',
      placeKey: 'mac'
    },
    {
      kind: 'bots',
      bots: [bot],
      hideBotCreated: false,
      view: DEFAULT_BOT_SIDEBAR_VIEW,
      enabled: true,
      takesCreate: true,
      takesTemplates: true,
      waits: {},
      needsYou: { bot: items }
    },
    bot,
    [],
    100,
    {
      workers: { working, permission, failed: 0 },
      access: access
        ? [
            {
              requestId: 'request',
              botId: bot.id,
              source: 'slack',
              workspaceId: 'team',
              workspaceName: 'Team',
              requester: { id: 'person', name: 'A', handle: 'a', detail: 'Person' },
              createdAt: 10,
              expiresAt: 200
            }
          ]
        : []
    },
    t
  )
  if (result.kind !== 'bot') {
    throw new Error('Expected a bot')
  }
  return result
}

let tree: ReactTestRenderer
afterEach(() => {
  act(() => tree.unmount())
})
function render(element: ReactElement) {
  act(() => {
    tree = create(element)
  })
  return tree.root
}

function conversation(current: ConversationBot) {
  let destination = ''
  const root = render(
    createElement(BotConversation, {
      bot: current,
      rows: [current],
      client: null,
      bottomInset: 0,
      target: { current: null },
      onSelect() {},
      onComputer() {},
      onDirectory() {},
      onWorkspace: () => {
        destination = 'workspace'
      },
      onOpenPane: (key) => {
        destination = key
      }
    })
  )
  const workspace = root.findByProps({ accessibilityLabel: 'Workspace' })
  const chat = root.findByType(HostProtocolGate)
  const readingOrder = root.findAll((node) => node === workspace || node === chat)
  expect(readingOrder[0]).toBe(workspace)
  return {
    root,
    openWorkspace() {
      act(() => workspace.props.onPress())
      return destination
    },
    openFromMore() {
      act(() => root.findByProps({ accessibilityLabel: 'Bot actions' }).props.onPress())
      const entry = root
        .findAllByProps({ accessibilityLabel: 'Workspace' })
        .find((node) => node !== workspace)
      if (!entry) {
        return null
      }
      act(() => entry.props.onPress())
      return destination
    }
  }
}

it.each([{ items: 1 }, { access: true }])(
  'opens the single pending request from the workspace button without workers %o',
  (facts) => {
    const current = row(facts)
    expect(current.needsYou).toBe(1)
    expect(conversation(current).openWorkspace()).toBe('bot-items')
  }
)

it('keeps both pending items and worker approvals reachable when they coexist', () => {
  const chat = conversation(row({ items: 1, permission: 1 }))
  expect(chat.openWorkspace()).toBe('bot-items')
  expect(chat.openFromMore()).toBe('workspace')
})

it.each([{}, { working: 1 }, { permission: 1 }])(
  'opens the workspace when there are no separate requests %o',
  (facts) => {
    const chat = conversation(row(facts))
    expect(chat.openWorkspace()).toBe('workspace')
    expect(chat.openFromMore()).toBeNull()
  }
)

it.each([{ items: 2 }, { working: 1 }, { permission: 1 }])(
  'keeps activity in the existing controls without a second row of text %o',
  (facts) => {
    const current = row(facts)
    const { root } = conversation(current)
    const visibleText = root
      .findAll((node) => String(node.type) === 'Text')
      .flatMap((node) => node.children)
    expect(visibleText).toEqual([current.title])
    const workspace = root.findByProps({ accessibilityLabel: 'Workspace' })
    const badge = workspace.findAll(
      (node) => node.props.style?.backgroundColor === getMobilePalette().agentQuestion
    )
    expect(badge).toHaveLength(current.needsYou ? 1 : 0)
    expect(workspace.props.accessibilityValue?.text).toBe(
      current.needsYou ? `${current.needsYou} pending` : undefined
    )
  }
)

function directory(search: HomeBotsSearch) {
  const pending = row({ access: true })
  const quiet = { ...row(), key: 'quiet', title: 'Other', bot: { ...bot, id: 'quiet' } }
  const paused = {
    ...row({ items: 1 }),
    key: 'paused',
    title: 'Paused',
    bot: { ...bot, id: 'paused', paused: true }
  }
  const host = {
    id: 'mac',
    name: 'Mac',
    endpoint: 'ws://mac',
    lastConnected: 100,
    deviceToken: 'token',
    publicKeyB64: 'key'
  }
  const data: MobileHomeData = {
    bots: {
      rows: [pending, paused, quiet],
      needsYou: 2,
      unavailable: [],
      awaiting: false,
      listable: true,
      computers: [],
      labels: new Map(),
      activityByHost: new Map()
    },
    hostCatalog: [{ ...host, credentialStatus: 'ready', profile: host }],
    sortedHosts: [host],
    connectedHosts: [host],
    hostCatalogLoaded: true,
    hostCatalogAuthoritative: true,
    allClients: [],
    router,
    hostStates: { mac: 'connected' },
    autoConnectHostIds: [],
    hostAttempts: {},
    hostLastConnected: {},
    hostConnections: {},
    hostsConnecting: false,
    now: 100,
    needsYouByHost: {},
    refreshAgents: async () => {},
    setHostCatalog() {},
    sortedHostCatalog: [],
    unreachableHosts: new Set(),
    worktreeInfo: {}
  }
  const destinations: string[] = []
  function Directory() {
    const [current, setSearch] = useState(search)
    return createElement(MobileHomeBotsTab, {
      data,
      search: current,
      onSearchChange: setSearch,
      active: true,
      bottomInset: 0,
      onAddComputer() {},
      onOpenComputers() {},
      onOpenBot: (selected, pane) => destinations.push(`${selected.title}/${pane}`)
    })
  }
  return { root: render(createElement(Directory)), destinations }
}

it('keeps the access request reachable from the directory opened in search mode', () => {
  const { root, destinations } = directory(NEW_HOME_BOTS_SEARCH)
  const request = root.find(
    (node) =>
      node.props.accessibilityRole === 'button' &&
      node.props.accessibilityLabel.startsWith('Review')
  )
  act(() => request.props.onPress())
  expect(destinations).toEqual(['Review/bot-items'])
})

it('narrows pending requests with the directory search', () => {
  const { root } = directory({ ...NEW_HOME_BOTS_SEARCH, query: 'other' })
  expect(root.findAllByProps({ accessibilityRole: 'button' })).toHaveLength(0)
  expect(root.findByProps({ grouped: true }).props.rows).toMatchObject([{ title: 'Other' }])
})
it('clears the query and both filters so pending and paused bots return together', () => {
  const { root } = directory({ query: 'absent', filter: { showPaused: false, needsYouOnly: true } })
  const empty = root.find((node) => typeof node.props.onClear === 'function')
  act(() => empty.props.onClear())
  const result = root.findByProps({ grouped: true })
  expect(result.props.rows).toMatchObject([
    { title: 'Review' },
    { title: 'Paused' },
    { title: 'Other' }
  ])
})
