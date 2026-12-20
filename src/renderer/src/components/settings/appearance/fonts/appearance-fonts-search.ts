import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { translateSearchKeyword } from '../../search/settings-search-keywords'
import type { SettingsSearchEntry } from '../../search/settings-search'

export function getAppearanceFontsTitle(t: Translate = translate): string {
  return t('settings.appearance.fonts.title', 'Fonts')
}

const fontKeywords = (): string[] => [
  ...translateSearchKeyword('auto.components.settings.appearance.search.24094af355', 'font'),
  ...translateSearchKeyword('auto.components.settings.appearance.search.a0e09aed9c', 'typeface'),
  ...translateSearchKeyword('auto.components.settings.appearance.search.8b36fb3f64', 'typography'),
  ...translateSearchKeyword('settings.editor.search.family', 'family')
]

export const getAppearanceFontEntriesByKey = createLocalizedCatalog(
  () =>
    ({
      global: {
        targetSectionId: 'appearance-font-global',
        title: translate('settings.appearance.fonts.global', 'Global font'),
        description: translate(
          'settings.appearance.fonts.globalDescription',
          'Interface, chat and code use this font unless set below.'
        ),
        keywords: [
          ...fontKeywords(),
          ...translateSearchKeyword('settings.appearance.fonts.keywordDefault', 'default')
        ]
      },
      interface: {
        targetSectionId: 'appearance-font-interface',
        title: translate('settings.appearance.fonts.interface', 'Interface font'),
        description: translate(
          'settings.appearance.fonts.interfaceDescription',
          'Menus, sidebars and the rest of the Karas interface.'
        ),
        keywords: [
          ...fontKeywords(),
          ...translateSearchKeyword('auto.components.settings.appearance.search.fab91464dd', 'ide'),
          ...translateSearchKeyword(
            'auto.components.settings.appearance.search.5095258df2',
            'interface'
          ),
          ...translateSearchKeyword('auto.components.settings.appearance.search.36e006efc1', 'app'),
          ...translateSearchKeyword('auto.components.settings.appearance.search.2f12e1aa3a', 'ui')
        ]
      },
      chat: {
        targetSectionId: 'appearance-font-chat',
        title: translate('settings.appearance.fonts.chat', 'Chat font'),
        description: translate(
          'settings.appearance.chat.fontFamilyDescription',
          'Font used for messages, activity, and the message box.'
        ),
        keywords: [
          ...fontKeywords(),
          ...translateSearchKeyword('settings.appearance.chat.title', 'Chat UI')
        ]
      },
      code: {
        targetSectionId: 'appearance-font-code',
        title: translate('settings.appearance.fonts.code', 'Code font'),
        description: translate(
          'settings.appearance.fonts.codeDescription',
          'Code blocks, diffs, commands and tool output in chat.'
        ),
        keywords: [
          ...fontKeywords(),
          ...translateSearchKeyword('auto.components.settings.general.search.3ca5ab78a5', 'code'),
          ...translateSearchKeyword('settings.appearance.chat.title', 'Chat UI'),
          ...translateSearchKeyword('settings.appearance.fonts.keywordMonospace', 'monospace')
        ]
      },
      terminal: {
        targetSectionId: 'appearance-font-terminal',
        title: translate('settings.appearance.fonts.terminal', 'Terminal font'),
        description: translate(
          'auto.components.settings.terminal.search.0acdc17891',
          'Default terminal font family for new panes and live updates.'
        ),
        keywords: [
          ...fontKeywords(),
          ...translateSearchKeyword(
            'auto.components.settings.terminal.search.f66a7cf715',
            'terminal'
          )
        ]
      },
      editor: {
        targetSectionId: 'appearance-font-editor',
        title: translate('settings.appearance.fonts.editor', 'Editor font'),
        description: translate(
          'auto.components.settings.EditorFontFamilySetting.description',
          'Font used by file editors and diff views, and by Markdown code when set. Leave empty to follow the terminal font.'
        ),
        keywords: [
          ...fontKeywords(),
          ...translateSearchKeyword('auto.components.settings.general.search.e1ee631696', 'editor'),
          ...translateSearchKeyword(
            'auto.components.settings.general.search.editorFontKw',
            'font',
            {
              aliases: ['cjk']
            }
          )
        ]
      }
    }) satisfies Record<string, SettingsSearchEntry>
)

export function getAppearanceFontSearchEntries(): SettingsSearchEntry[] {
  return Object.values(getAppearanceFontEntriesByKey())
}
