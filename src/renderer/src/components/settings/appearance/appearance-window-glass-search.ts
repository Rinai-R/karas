import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import type { SettingsSearchEntry } from '../search/settings-search'
import { searchKeywordTranslator } from '../search/settings-search-keywords'

export function getWindowGlassEntriesByKey(t: Translate = translate) {
  const translateSearchKeyword = searchKeywordTranslator(t)
  const glassKeywords = [
    ...translateSearchKeyword('auto.components.settings.terminal.search.0838b3717b', 'window'),
    ...translateSearchKeyword('auto.components.settings.terminal.search.71eb45e293', 'blur'),
    ...translateSearchKeyword('auto.components.settings.terminal.search.f6dd9ff606', 'background'),
    ...translateSearchKeyword(
      'auto.components.settings.terminal.search.4f7f8f28ca',
      'transparency'
    ),
    'glass',
    'frosted',
    '毛玻璃'
  ]
  const opacityKeywords = [
    ...translateSearchKeyword('auto.components.settings.terminal.search.46d99ef4bb', 'opacity'),
    ...translateSearchKeyword(
      'auto.components.settings.terminal.search.4f7f8f28ca',
      'transparency'
    ),
    ...translateSearchKeyword('auto.components.settings.terminal.search.f6dd9ff606', 'background'),
    ...translateSearchKeyword('auto.components.settings.terminal.search.7db59c4738', 'alpha'),
    '不透明度',
    '毛玻璃'
  ]
  return {
    glass: {
      targetSectionId: 'appearance-window-glass',
      title: t('settings.pages.appearance.glass', 'Frosted glass'),
      description: t(
        'settings.pages.appearance.glassDescription',
        'Blur the background behind the entire window.'
      ),
      keywords: glassKeywords
    },
    opacity: {
      targetSectionId: 'appearance-window-opacity',
      title: t('settings.pages.appearance.windowOpacity', 'Window opacity'),
      keywords: opacityKeywords
    },
    material: {
      title: t('settings.windowMaterial.fc2ba9b528', 'Window material'),
      description: t(
        'settings.windowMaterial.description',
        'What shows behind translucent windows (chat, sidebars, and terminals). Requires restart.'
      ),
      keywords: [
        ...glassKeywords,
        ...translateSearchKeyword(
          'auto.components.settings.terminal.search.6c2f9f05c8',
          'vibrancy'
        ),
        ...translateSearchKeyword('settings.windowMaterial.keywords.acrylic', 'acrylic'),
        '模糊质感',
        '侧边栏透色'
      ]
    },
    backgroundOpacity: {
      title: t('settings.windowGlass.backgroundOpacity', 'Window background opacity'),
      description: t(
        'settings.windowGlass.backgroundOpacityDescription',
        'Controls translucency for chat, terminals, and the window canvas. Lower values reveal the desktop or blur behind Karas.'
      ),
      keywords: opacityKeywords
    }
  } satisfies Record<string, SettingsSearchEntry>
}

/** A web client has no window of its own to frost. */
export function getWindowGlassEntries(t: Translate = translate): SettingsSearchEntry[] {
  const { backgroundOpacity, ...windowEntries } = getWindowGlassEntriesByKey(t)
  return isWebClientLocation()
    ? [backgroundOpacity]
    : [...Object.values(windowEntries), backgroundOpacity]
}
