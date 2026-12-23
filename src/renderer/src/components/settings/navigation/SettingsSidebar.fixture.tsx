import {
  Bell,
  Bot,
  Keyboard,
  MessageSquare,
  Mic,
  Palette,
  Server,
  Terminal,
  UserRoundCog
} from 'lucide-react'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import { defineFixture } from '../../../component-fixtures/component-fixture'
import { i18n } from '../../../i18n/i18n'
import { SettingsHeader } from './SettingsHeader'
import { SettingsSidebar } from './SettingsSidebar'
import type { SettingsSearchResult } from './settings-search-results'

const MOCK_GROUPS = [
  {
    id: 'interface',
    title: 'Appearance & Interaction',
    sections: [
      { id: 'appearance', title: 'Appearance', icon: Palette },
      { id: 'notifications', title: 'Notifications', icon: Bell },
      { id: 'shortcuts', title: 'Shortcuts', icon: Keyboard }
    ]
  },
  {
    id: 'conversation',
    title: 'Chat & Terminal',
    sections: [
      { id: 'chat', title: 'Chat & Agents', icon: MessageSquare },
      { id: 'terminal', title: 'Terminal', icon: Terminal },
      { id: 'voice', title: 'Voice', icon: Mic }
    ]
  },
  {
    id: 'collaboration',
    title: 'Collaboration & Connections',
    sections: [
      { id: 'bots', title: 'Bots & Triggers', icon: Bot },
      { id: 'servers', title: 'Remote Control', icon: Server }
    ]
  },
  {
    id: 'system',
    title: 'System',
    sections: [{ id: 'system', title: 'Accounts & System', icon: UserRoundCog }]
  }
]

const MOCK_SEARCH_CANDIDATES: SettingsSearchResult[] = [
  ...MOCK_GROUPS.flatMap((group) =>
    group.sections.map((section) => ({
      key: `${section.id}\u0000${section.title}`,
      section: {
        id: section.id,
        title: section.title,
        description: '',
        icon: section.icon,
        searchEntries: []
      },
      entry: { title: section.title, keywords: ['setting', 'option', 'font', 'theme'] },
      isPane: true,
      targetId: section.id
    }))
  ),
  ...Array.from({ length: 24 }, (_, index) => ({
    key: `terminal\u0000Terminal option ${index + 1}`,
    section: {
      id: 'terminal',
      title: 'Terminal',
      description: '',
      icon: Terminal,
      searchEntries: []
    },
    entry: {
      title: `Terminal font & scrollback option ${index + 1}`,
      keywords: ['font', 'terminal', 'size', 'option']
    },
    isPane: false,
    targetId: `terminal-opt-${index + 1}`
  })),
  {
    key: 'appearance\u0000Unique single match target',
    section: {
      id: 'appearance',
      title: 'Appearance',
      description: '',
      icon: Palette,
      searchEntries: []
    },
    entry: { title: 'Unique single match target', keywords: ['unique-one-item'] },
    isPane: false,
    targetId: 'unique-single'
  }
]

function SidebarShell({
  height = 460,
  narrow = false,
  activeSectionId = 'chat'
}: {
  height?: number
  narrow?: boolean
  activeSectionId?: string
}): React.JSX.Element {
  return (
    <div
      className="flex overflow-hidden bg-background text-foreground"
      style={{ height: `${height}px` }}
    >
      <div className={narrow ? 'flex w-[220px] shrink-0 [&>aside]:w-[220px]' : 'flex shrink-0'}>
        <SettingsSidebar
          activeSectionId={activeSectionId}
          settings={null}
          generalGroups={MOCK_GROUPS}
          searchCandidates={MOCK_SEARCH_CANDIDATES}
          searchAutoFocus={false}
          onBack={() => {}}
          onSelectSection={() => {}}
          onOpenSearchResult={() => {}}
        />
      </div>
      <div className="flex min-w-0 flex-1 flex-col bg-background">
        <SettingsHeader title="Agents" onParent={() => {}} onClose={() => {}} />
        <div className="flex-1 p-5 text-xs text-muted-foreground">Sample settings pane content</div>
      </div>
    </div>
  )
}

const DEFAULT_SETTINGS = getDefaultSettings('/tmp/mock-home')

export const rest = defineFixture({
  width: 520,
  render: () => <SidebarShell />,
  interact: async (frame) => {
    await i18n.changeLanguage('en')
    await new Promise((resolve) => requestAnimationFrame(resolve))
    const aside = frame.querySelector('aside')
    if (!aside) {
      throw new Error('Missing sidebar')
    }
    const asideLeft = aside.getBoundingClientRect().left
    const backBtn = aside.querySelector('button')
    const backIcon = backBtn?.querySelector('svg')
    const backLabel = backBtn?.querySelector('span')
    const searchIcon = aside.querySelector('input')?.parentElement?.querySelector('svg')
    const searchInput = aside.querySelector('input')
    const heading = aside.querySelector('p')
    const navBtn = aside.querySelector<HTMLButtonElement>('button[data-current="true"]')
    const navIcon = navBtn?.querySelector('svg')
    const navLabel = navBtn?.querySelector('span')
    if (
      !backIcon ||
      !backLabel ||
      !searchIcon ||
      !searchInput ||
      !heading ||
      !navIcon ||
      !navLabel
    ) {
      throw new Error('Missing expected sidebar elements')
    }
    const assertRail = (name: string, actual: number, expected: number): void => {
      if (Math.abs(actual - expected) > 1) {
        throw new Error(`${name} rail mismatch: got ${actual.toFixed(1)}px, expected ${expected}px`)
      }
    }
    assertRail('Back icon', backIcon.getBoundingClientRect().left - asideLeft, 24)
    assertRail('Search icon', searchIcon.getBoundingClientRect().left - asideLeft, 24)
    assertRail('Nav icon', navIcon.getBoundingClientRect().left - asideLeft, 24)
    assertRail('Back label', backLabel.getBoundingClientRect().left - asideLeft, 48)
    assertRail('Nav label', navLabel.getBoundingClientRect().left - asideLeft, 48)
    assertRail('Search box', searchInput.getBoundingClientRect().left - asideLeft, 12)
  }
})

export const scrolled = defineFixture({
  width: 520,
  render: () => <SidebarShell />,
  interact: async (frame) => {
    await i18n.changeLanguage('en')
    const scroller = frame.querySelector<HTMLDivElement>('aside .overflow-y-auto')
    if (!scroller) {
      throw new Error('Missing nav scroller')
    }
    const topBefore = scroller.getBoundingClientRect().top
    scroller.scrollTop = 64
    scroller.dispatchEvent(new Event('scroll', { bubbles: false }))
    await new Promise((resolve) => requestAnimationFrame(resolve))
    const topAfter = scroller.getBoundingClientRect().top
    if (Math.abs(topAfter - topBefore) > 0.1) {
      throw new Error(`Layout shift on scroll: ${topBefore} -> ${topAfter}`)
    }
  }
})

export const searchManyScrolled = defineFixture({
  width: 520,
  store: { settingsSearchInputQuery: 'font' },
  render: () => <SidebarShell height={380} />,
  interact: async (frame) => {
    await new Promise((resolve) => requestAnimationFrame(resolve))
    const scroller = frame.querySelector<HTMLDivElement>('aside .overflow-y-auto')
    if (scroller) {
      scroller.scrollTop = 80
      scroller.dispatchEvent(new Event('scroll', { bubbles: false }))
      await new Promise((resolve) => requestAnimationFrame(resolve))
    }
  }
})

export const searchSingleItem = defineFixture({
  width: 520,
  store: { settingsSearchInputQuery: 'unique-one-item' },
  render: () => <SidebarShell height={380} />
})

export const searchNoMatch = defineFixture({
  width: 520,
  store: { settingsSearchInputQuery: 'zzzz-no-match' },
  render: () => <SidebarShell height={380} />
})

export const narrowGerman = defineFixture({
  width: 440,
  store: { settings: { ...DEFAULT_SETTINGS, uiLanguage: 'de' } },
  render: () => <SidebarShell narrow />,
  interact: async () => {
    await i18n.changeLanguage('de')
    await new Promise((resolve) => requestAnimationFrame(resolve))
  }
})
