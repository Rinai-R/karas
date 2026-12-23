import { translate } from '@/i18n/i18n'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import type { SettingsSearchEntry } from '../search/settings-search'
import { translateSearchKeyword } from '../search/settings-search-keywords'

const getTypedEntry = createLocalizedCatalog((): SettingsSearchEntry => ({
  targetSectionId: 'chat-permissions',
  title: translate('settings.pages.chat.defaultPermission', 'Default permission'),
  keywords: translateSearchKeyword('settings.chat.permissionsTitle', 'Permissions for new chats')
}))

const getLegacyEntry = createLocalizedCatalog((): SettingsSearchEntry => ({
  ...getTypedEntry(),
  description: translate(
    'settings.chat.permissionsDescription',
    'New chats only. Agent-specific defaults are in Settings → Agents.'
  )
}))

export function getChatPermissionSearchEntry(typedPermissions = false): SettingsSearchEntry {
  return typedPermissions ? getTypedEntry() : getLegacyEntry()
}
