import { translate } from '@/i18n/i18n'
import { translateSearchKeyword } from '../search/settings-search-keywords'
import type { SettingsSearchEntry } from '../search/settings-search'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { getRendererAppPlatform } from '@/app-shell/platform/renderer-app-platform'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { getNotificationsAdvancedSearchEntries } from './notifications-advanced-search'

const getNotificationsPrimaryCatalog = createLocalizedCatalog(() => [
  {
    title: translate('settings.pages.notifications.enabled', 'Allow desktop notifications'),
    description: translate(
      'auto.components.settings.notifications.search.0534c76311',
      'Master switch for Karas desktop notifications.'
    ),
    keywords: [
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.ca8faa40d7',
        'notifications'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.51ae2183e1',
        'desktop'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.72539aede4',
        'system'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.adbc3a0fcf',
        'native'
      )
    ]
  },
  {
    title: translate('settings.pages.notifications.agentTaskComplete', 'Agent finishes work'),
    description: translate(
      'auto.components.settings.notifications.search.10d83ef8dc',
      'Notify when a coding agent transitions from working to idle.'
    ),
    keywords: [
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.ca8faa40d7',
        'notifications'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.7fa07e9600',
        'agent'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.5f7472d3fb',
        'complete'
      ),
      ...translateSearchKeyword('auto.components.settings.notifications.search.dd9d3e5f0f', 'idle'),
      ...translateSearchKeyword('auto.components.settings.notifications.search.193e1f107c', 'task')
    ]
  },
  {
    title: translate('settings.pages.notifications.agentNeedsInput', 'Agent needs input'),
    description: translate(
      'auto.components.settings.notifications.search.c9b2b656e0',
      'Notify when a coding agent asks for permission or has a question.'
    ),
    keywords: [
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.ca8faa40d7',
        'notifications'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.7fa07e9600',
        'agent'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.b8bf5471d1',
        'permission'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.5b9dafd570',
        'question'
      ),
      ...translateSearchKeyword('auto.components.settings.notifications.search.009548060d', 'input')
    ]
  },
  {
    title: translate('settings.pages.notifications.terminalBell', 'Terminal bell'),
    description: translate(
      'auto.components.settings.notifications.search.d3f1c48677',
      'Notify when a background terminal emits a bell character.'
    ),
    keywords: [
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.ca8faa40d7',
        'notifications'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.c638ae989d',
        'terminal'
      ),
      ...translateSearchKeyword('auto.components.settings.notifications.search.ae0487f8fd', 'bell'),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.a2ab73b325',
        'attention'
      )
    ]
  },
  {
    title: translate('settings.pages.notifications.suppressWhenFocused', 'Mute while using Karas'),
    description: translate(
      'settings.pages.notifications.suppressWhenFocusedDescription',
      'Skip notifications for the workspace you’re looking at.'
    ),
    keywords: [
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.ca8faa40d7',
        'notifications'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.a4c3b29a3c',
        'focused'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.fa60d8e4ab',
        'suppress'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.notifications.search.4ada6bfde9',
        'filtering'
      )
    ]
  }
])

const getDockBadgeCatalog = createLocalizedCatalog(() => [
  {
    title: translate('settings.pages.notifications.dockUnreadBadge', 'Show unread badge in Dock'),
    description: translate(
      'settings.notifications.dockUnreadBadge.description',
      'Show how many workspaces have unread activity on the Dock icon. Off by default.'
    ),
    keywords: [
      ...translateSearchKeyword('settings.notifications.dockUnreadBadge.search.dock', 'dock'),
      ...translateSearchKeyword('settings.notifications.dockUnreadBadge.search.badge', 'badge'),
      ...translateSearchKeyword('settings.notifications.dockUnreadBadge.search.unread', 'unread')
    ]
  }
])

export function getNotificationsPaneSearchEntries(): SettingsSearchEntry[] {
  return [
    ...getNotificationsPrimaryCatalog(),
    // Only the macOS desktop app shows the Dock row.
    ...(getRendererAppPlatform() === 'darwin' && !isWebClientLocation()
      ? getDockBadgeCatalog()
      : []),
    ...getNotificationsAdvancedSearchEntries()
  ]
}
