import { translate } from '@/i18n/i18n'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'

/** The rows that stand for the full per-agent settings pane. */
export const getChatAgentSettingsEntriesByKey = createLocalizedCatalog(() => ({
  agentSettings: {
    targetSectionId: 'chat-agent-settings',
    title: translate('settings.pages.chat.agentSettings', 'Agent launch settings'),
    description: translate(
      'settings.pages.chat.agentSettingsCopy',
      'Command, arguments and environment for each agent.'
    )
  },
  permissionsByAgent: {
    targetSectionId: 'chat-agent-permissions',
    title: translate('settings.chat.permissionsAgentList', 'Permissions for new chats, by agent'),
    description: translate(
      'settings.chat.permissionsDescriptionOwnAgents',
      'New chats follow each agent’s permission in Settings → Agents.'
    )
  }
}))
