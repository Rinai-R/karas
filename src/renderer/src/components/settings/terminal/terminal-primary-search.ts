import { translate } from '@/i18n/i18n'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import type { SettingsSearchEntry } from '../search/settings-search'
import { translateSearchKeyword } from '../search/settings-search-keywords'
import { getTerminalTypographySearchEntries } from './appearance/terminal-typography-search'
import { getTerminalThemeTargetSearchEntries } from './themes/terminal-theme-search'

export const getTerminalThemeSearchEntry = createLocalizedCatalog((): SettingsSearchEntry => ({
  title: translate('auto.components.settings.AppearancePane.932ff1fbff', 'Theme'),
  keywords: getTerminalThemeTargetSearchEntries()[0].keywords
}))

export const getTerminalTypographyLinkSearchEntry = createLocalizedCatalog(
  (): SettingsSearchEntry => ({
    title: translate('settings.pages.terminal.typography', 'Terminal typography'),
    keywords: [
      ...getTerminalTypographySearchEntries()[0].keywords,
      ...translateSearchKeyword('auto.components.settings.appearance.search.24094af355', 'font')
    ]
  })
)

const scrollKeywords = (): string[] => [
  ...translateSearchKeyword('auto.components.settings.TerminalPane.81694f1584', 'terminal'),
  ...translateSearchKeyword('auto.components.settings.terminal.search.scroll', 'scroll'),
  ...translateSearchKeyword('auto.components.settings.terminal.search.scrolling', 'scrolling'),
  ...translateSearchKeyword('auto.components.settings.terminal.search.speed', 'speed'),
  ...translateSearchKeyword('auto.components.settings.terminal.search.wheel', 'wheel'),
  ...translateSearchKeyword('auto.components.settings.terminal.search.trackpad', 'trackpad')
]

export const getTerminalScrollSpeedSearchEntry = createLocalizedCatalog(
  (): SettingsSearchEntry => ({
    title: translate('settings.pages.terminal.scrollSpeed', 'Scroll speed'),
    description: translate(
      'auto.components.settings.TerminalPane.scrollSpeed.normalDescription',
      'Scrollback wheel multiplier.'
    ),
    keywords: scrollKeywords()
  })
)

export const getTerminalFastScrollSpeedSearchEntry = createLocalizedCatalog(
  (): SettingsSearchEntry => ({
    title: translate('settings.pages.terminal.fastScrollSpeed', 'Fast scroll speed'),
    description: translate(
      'auto.components.settings.TerminalPane.scrollSpeed.fastDescription',
      'Extra multiplier while scrolling with a modifier key.'
    ),
    keywords: [
      ...scrollKeywords(),
      ...translateSearchKeyword('components.settings.terminal.search.fastScroll', 'fast scroll')
    ]
  })
)

export const getTerminalTuiScrollSpeedSearchEntry = createLocalizedCatalog(
  (): SettingsSearchEntry => ({
    title: translate('settings.pages.terminal.tuiScrollSpeed', 'Full-screen app scroll speed'),
    description: translate(
      'auto.components.settings.TerminalPane.scrollSpeed.tuiDescription',
      'Discrete wheel reports for full-screen terminal apps.'
    ),
    keywords: [
      ...scrollKeywords(),
      ...translateSearchKeyword('auto.components.settings.terminal.search.tui', 'tui', {
        aliases: ['opencode']
      })
    ]
  })
)
