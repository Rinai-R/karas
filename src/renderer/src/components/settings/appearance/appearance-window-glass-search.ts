import { translate } from '@/i18n/i18n'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import type { SettingsSearchEntry } from '../search/settings-search'
import { translateSearchKeyword } from '../search/settings-search-keywords'

export const getWindowGlassEntries = createLocalizedCatalog((): SettingsSearchEntry[] => [
  {
    title: translate('settings.windowMaterial.fc2ba9b528', 'Window material'),
    description: translate(
      'settings.windowMaterial.description',
      'What shows behind translucent windows (chat, sidebars, and terminals). Requires restart.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.terminal.search.0838b3717b', 'window'),
      ...translateSearchKeyword('auto.components.settings.terminal.search.71eb45e293', 'blur'),
      ...translateSearchKeyword(
        'auto.components.settings.terminal.search.f6dd9ff606',
        'background'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.terminal.search.4f7f8f28ca',
        'transparency'
      ),
      ...translateSearchKeyword('auto.components.settings.terminal.search.6c2f9f05c8', 'vibrancy'),
      ...translateSearchKeyword('settings.windowMaterial.keywords.acrylic', 'acrylic'),
      'glass',
      'frosted',
      '毛玻璃',
      '模糊质感',
      '侧边栏透色'
    ]
  },
  {
    title: translate('settings.windowGlass.backgroundOpacity', 'Window background opacity'),
    description: translate(
      'settings.windowGlass.backgroundOpacityDescription',
      'Controls translucency for chat, terminals, and the window canvas. Lower values reveal the desktop or blur behind Karas.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.terminal.search.46d99ef4bb', 'opacity'),
      ...translateSearchKeyword(
        'auto.components.settings.terminal.search.4f7f8f28ca',
        'transparency'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.terminal.search.f6dd9ff606',
        'background'
      ),
      ...translateSearchKeyword('auto.components.settings.terminal.search.7db59c4738', 'alpha'),
      '不透明度',
      '毛玻璃'
    ]
  }
])
