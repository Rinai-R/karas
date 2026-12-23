import type { RuntimeClientTarget } from '../../../../../shared/remote-runtime/host-catalog/runtime-client-target'
import { AGENT_DEFAULT_SURFACE_SECTION_ID } from '../agents/agents-search'
import { BOT_TRIGGERS_SECTION_ID } from '../bots/bot-settings-section-ids'
import { CHAT_LAUNCH_DEFAULT_SECTION_ID } from '../chat/chat-launch-search'
import { FLOATING_WORKSPACE_TARGET_ID } from '../floating-workspaces/floating-workspace-search'
import { PRIMARY_SELECTION_PASTE_TARGET_ID } from '../input/input-search'
import { GENERAL_SETTING_ANCHORS } from '../general/general-setting-anchors'

export const SETTINGS_PAGE_GROUPS = [
  {
    id: 'interface',
    titleKey: 'settings.navigation.interfaceGroup',
    titleDefault: 'Appearance & Interaction',
    pages: ['appearance', 'notifications', 'shortcuts']
  },
  {
    id: 'conversation',
    titleKey: 'settings.navigation.conversationGroup',
    titleDefault: 'Chat & Terminal',
    pages: ['chat', 'terminal', 'voice']
  },
  {
    id: 'collaboration',
    titleKey: 'settings.navigation.collaborationGroup',
    titleDefault: 'Collaboration & Connections',
    pages: ['bots', 'integrations', 'servers']
  },
  {
    id: 'system',
    titleKey: 'settings.navigation.systemGroup',
    titleDefault: 'System',
    pages: ['system']
  }
] as const

export type SettingsPageId = (typeof SETTINGS_PAGE_GROUPS)[number]['pages'][number]

export const DEFAULT_SETTINGS_PAGE_ID: SettingsPageId = 'appearance'

const PAGE_IDS: ReadonlySet<string> = new Set(SETTINGS_PAGE_GROUPS.flatMap((group) => group.pages))

/** Panes a feature opens directly; the sidebar shows only the page they sit under. */
const PARENT_PAGES: ReadonlyMap<string, SettingsPageId> = new Map([
  ['agents', 'chat'],
  ['orchestration', 'chat'],
  ['computer-use', 'chat'],
  ['linear', 'integrations'],
  ['session-history', 'chat'],
  ['quick-commands', 'terminal'],
  ['shared-links', 'bots'],
  ['developer-permissions', 'system'],
  ['advanced', 'system'],
  ['experimental', 'system'],
  ['stats', 'system'],
  ['plugins', 'system']
])

export function isSettingsPage(sectionId: string): sectionId is SettingsPageId {
  return PAGE_IDS.has(sectionId)
}

/** The sidebar page a section belongs to, or null for project and tool panes outside every page. */
export function getSettingsPageId(sectionId: string): SettingsPageId | null {
  if (isSettingsPage(sectionId)) {
    return sectionId
  }
  return sectionId.startsWith('bot-') ? 'bots' : (PARENT_PAGES.get(sectionId) ?? null)
}

export function getSettingsPageGroup(
  sectionId: string
): (typeof SETTINGS_PAGE_GROUPS)[number] | undefined {
  const page = getSettingsPageId(sectionId)
  return SETTINGS_PAGE_GROUPS.find((group) => group.pages.some((id) => id === page))
}

/** Links saved before panes were merged, or opened by features, land on the row's new home. */
export function resolveMergedSettingsPane(
  pane: string,
  sectionId: string | undefined,
  hostScope?: RuntimeClientTarget
): { pageId: SettingsPageId; targetId: string } | null {
  switch (pane) {
    case 'general':
      if (sectionId === 'cli' || sectionId === GENERAL_SETTING_ANCHORS.cliSkill) {
        return { pageId: 'system', targetId: sectionId }
      }
      return null
    case 'agents':
      if (hostScope) {
        return null
      }
      if (sectionId === AGENT_DEFAULT_SURFACE_SECTION_ID) {
        return { pageId: 'chat', targetId: CHAT_LAUNCH_DEFAULT_SECTION_ID }
      }
      return sectionId ? null : { pageId: 'chat', targetId: 'chat-agents' }
    case 'input':
      return { pageId: 'terminal', targetId: sectionId ?? PRIMARY_SELECTION_PASTE_TARGET_ID }
    case 'floating-workspace':
      return { pageId: 'appearance', targetId: sectionId ?? FLOATING_WORKSPACE_TARGET_ID }
    case 'automations':
      return { pageId: 'bots', targetId: sectionId ?? BOT_TRIGGERS_SECTION_ID }
    case 'karas-account':
      return { pageId: 'system', targetId: sectionId ?? 'accounts' }
    case 'accounts':
    case 'updates':
    case 'privacy':
      return { pageId: 'system', targetId: sectionId ?? pane }
    default:
      return null
  }
}
