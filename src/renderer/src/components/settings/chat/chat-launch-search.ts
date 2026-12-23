import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import { getAgentCatalog, type AgentCatalogEntry } from '@/lib/agent-catalog/agent-catalog'
import type { SettingsSearchEntry } from '../search/settings-search'
import { translateSearchKeyword } from '../search/settings-search-keywords'

export const CHAT_LAUNCH_DEFAULT_SECTION_ID = 'chat-launch-default'

export const getChatLaunchTitle = (t: Translate = translate): string =>
  t('settings.pages.chat.launchTitle', 'Agent launch mode')

const launchKeywords = (t: Translate): string[] => [
  ...translateSearchKeyword('settings.appearance.chat.title', 'Chat UI', undefined, t),
  ...translateSearchKeyword('settings.chat.providers.searchCli', 'CLI', undefined, t),
  ...translateSearchKeyword('settings.chat.providers.searchTerminal', 'terminal', undefined, t)
]

const agentNames = (agent: AgentCatalogEntry): string[] => [
  agent.label,
  agent.id,
  ...(agent.searchAliases ?? [])
]

export function getChatLaunchEntriesByKey(t: Translate = translate) {
  return {
    default: {
      targetSectionId: CHAT_LAUNCH_DEFAULT_SECTION_ID,
      title: t('settings.pages.chat.launchDefault', 'Default'),
      keywords: [
        ...launchKeywords(t),
        ...translateSearchKeyword(
          'settings.agents.defaultSurfaceTitle',
          'Open agents as',
          undefined,
          t
        )
      ]
    },
    agents: {
      targetSectionId: 'chat-agent-launch',
      title: t('settings.chat.launch.agents', 'Default launch mode per agent'),
      description: t(
        'settings.chat.launch.agentsDescription',
        'Choose whether each agent opens in Chat UI or its CLI.'
      ),
      keywords: [
        ...launchKeywords(t),
        ...translateSearchKeyword(
          'settings.agents.chatChoiceTitle',
          'Open as chat or CLI',
          undefined,
          t
        ),
        ...translateSearchKeyword('settings.chat.providers.searchAgents', 'agents', undefined, t),
        ...getAgentCatalog().flatMap(agentNames)
      ]
    }
  } satisfies Record<string, SettingsSearchEntry>
}

export function getChatLaunchSearchEntries(t?: Translate): SettingsSearchEntry[] {
  return [
    { title: getChatLaunchTitle(t), targetSectionId: 'chat-agents' },
    ...Object.values(getChatLaunchEntriesByKey(t))
  ]
}

/** One agent's row: found by the list's own words or its name, never by another agent's name. */
export function getChatAgentRowEntry(
  agent: AgentCatalogEntry,
  t: Translate = translate
): SettingsSearchEntry {
  const { title, description } = getChatLaunchEntriesByKey(t).agents
  return {
    title: agent.label,
    description,
    keywords: [
      title,
      ...agentNames(agent),
      ...launchKeywords(t),
      ...translateSearchKeyword('settings.chat.providers.searchAgents', 'agents', undefined, t)
    ]
  }
}
