import type { SettingsSearchEntry } from '../search/settings-search'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { translate } from '@/i18n/i18n'
import { translateSearchKeyword } from '../search/settings-search-keywords'

export const getAppIconEntry = createLocalizedCatalog((): SettingsSearchEntry => ({
  targetSectionId: 'appearance-app-icon',
  title: translate('settings.pages.appearance.appIcon', 'App icon'),
  description: translate(
    'auto.components.settings.appearance.search.e80c2af428',
    'Choose the app icon shown in the Dock and window switcher.'
  ),
  keywords: [
    ...translateSearchKeyword('auto.components.settings.appearance.search.2cfb3420c0', 'app icon'),
    ...translateSearchKeyword('auto.components.settings.appearance.search.1f2880a9d5', 'karas'),
    ...translateSearchKeyword('auto.components.settings.appearance.search.d18b54ca90', 'dock'),
    ...translateSearchKeyword('auto.components.settings.appearance.search.e5bc35d59e', 'window'),
    ...translateSearchKeyword('auto.components.settings.appearance.search.651f35b2c6', 'switcher'),
    ...translateSearchKeyword('settings.appearance.appIcon.classicName', 'Charcoal Silver'),
    ...translateSearchKeyword('settings.appearance.appIcon.whiteName', 'Ink White'),
    ...translateSearchKeyword('settings.pages.appearance.iconTitanium', 'Titanium'),
    ...translateSearchKeyword('settings.pages.appearance.iconIndigo', 'Indigo')
  ]
}))

export const getCustomAppIconEntry = createLocalizedCatalog((): SettingsSearchEntry => ({
  targetSectionId: 'appearance-custom-app-icon',
  title: translate('settings.pages.appearance.customAppIcon', 'Custom app icon'),
  keywords: [
    ...translateSearchKeyword('auto.components.settings.appearance.search.2cfb3420c0', 'app icon'),
    ...translateSearchKeyword('settings.appearance.appIcon.customKeyword', 'custom'),
    ...translateSearchKeyword('settings.appearance.appIcon.importKeyword', 'import')
  ]
}))

// Web clients have no local Dock or taskbar to apply an imported file to.
export const getAppIconEntries = (): SettingsSearchEntry[] =>
  isWebClientLocation() ? [getAppIconEntry()] : [getAppIconEntry(), getCustomAppIconEntry()]
