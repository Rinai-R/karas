import { UserRoundCog } from 'lucide-react'
import { getAccountsPaneSearchEntries } from '@/components/settings/accounts/accounts-search'
import { DEVELOPER_PERMISSIONS_OVERVIEW_ID } from '@/components/settings/developer-permissions/developer-permissions-search'
import {
  getGeneralCliSearchEntries,
  getGeneralUpdatesCardSearchEntries
} from '@/components/settings/general/general-search'
import { getPrivacyPaneSearchEntries } from '@/components/settings/privacy/privacy-search'
import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import type { SettingsNavSection } from './settings-navigation-types'
import type { SettingsNavigationBuildOptions } from './settings-navigation-build-options'

/** Accounts, the CLI, macOS permissions, updates and privacy share the last page. */
export function buildSystemSettingsSection(
  {
    isMac,
    isWebClient,
    showUpdateDelay = true,
    showRemoteServerUpdates = false,
    showZcodeCliSetup = !isWebClient
  }: SettingsNavigationBuildOptions,
  t: Translate = translate
): SettingsNavSection {
  return {
    id: 'system',
    title: t('settings.navigation.systemPage', 'Accounts & System'),
    description: t(
      'settings.navigation.systemPageDescription',
      'AI accounts, system tools, updates and privacy.'
    ),
    icon: UserRoundCog,
    searchEntries: [
      {
        title: t('auto.components.settings.AccountsPane.94d351af4a', 'AI Accounts'),
        targetSectionId: 'accounts',
        keywords: [t('auto.components.settings.Settings.4198aae333', 'AI provider accounts')]
      },
      ...getAccountsPaneSearchEntries({ includeZcodeCliSetup: showZcodeCliSetup }),
      ...getGeneralCliSearchEntries(),
      ...(isMac && !isWebClient
        ? [
            {
              title: t('auto.components.settings.Settings.65660d4548', 'macOS Permissions'),
              targetSectionId: DEVELOPER_PERMISSIONS_OVERVIEW_ID
            }
          ]
        : []),
      ...getGeneralUpdatesCardSearchEntries({
        includeAutomaticUpdates: !isWebClient,
        includeUpdateDelay: showUpdateDelay,
        includeRemoteServerUpdates: showRemoteServerUpdates
      }),
      ...getPrivacyPaneSearchEntries()
    ]
  }
}
