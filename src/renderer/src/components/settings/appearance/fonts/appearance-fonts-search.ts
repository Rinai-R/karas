import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import { isMacUserAgent } from '@/app-shell/platform/user-agent-platform'
import { getEditorTypographySearchEntries } from '../../editor/editor-typography-search'
import { GENERAL_SETTING_ANCHORS } from '../../general/general-setting-anchors'
import { searchKeywordTranslator } from '../../search/settings-search-keywords'
import type { SettingsSearchEntry } from '../../search/settings-search'

export type FontArea = 'interface' | 'chat' | 'terminal' | 'editor'

export function getAppearanceFontsTitle(t: Translate = translate): string {
  return t('settings.appearance.fonts.title', 'Fonts')
}

export function getAppearanceFontEntriesByKey(t: Translate = translate) {
  const translateSearchKeyword = searchKeywordTranslator(t)
  const editorEntries = getEditorTypographySearchEntries()
  const fontKeywords = [
    ...translateSearchKeyword('auto.components.settings.appearance.search.24094af355', 'font'),
    ...translateSearchKeyword('auto.components.settings.appearance.search.a0e09aed9c', 'typeface'),
    ...translateSearchKeyword(
      'auto.components.settings.appearance.search.8b36fb3f64',
      'typography'
    ),
    ...translateSearchKeyword('settings.editor.search.family', 'family')
  ]
  const sizeKeywords = [
    ...translateSearchKeyword('auto.components.settings.terminal.search.8afdce471f', 'Font size'),
    'text size',
    '字号',
    '字体大小'
  ]
  const lineHeightKeywords = [
    ...translateSearchKeyword(
      'settings.appearance.chat.lineHeightKeywordLineHeight',
      'line height'
    ),
    ...translateSearchKeyword(
      'settings.appearance.chat.lineHeightKeywordLineSpacing',
      'line spacing'
    ),
    '行距'
  ]
  const weightKeywords = [
    ...translateSearchKeyword('auto.components.settings.editorTypography.weightKw', 'weight'),
    '字重'
  ]
  const ligatureKeywords = [
    ...translateSearchKeyword('auto.components.settings.editorTypography.ligaturesKw', 'ligatures'),
    ...translateSearchKeyword('auto.components.settings.editorTypography.ligatureKw', 'ligature'),
    ...translateSearchKeyword(
      'auto.components.settings.editorTypography.fontFeaturesKw',
      'font features'
    )
  ]
  const chatKeywords = [
    ...translateSearchKeyword('settings.appearance.chat.title', 'Chat UI'),
    ...translateSearchKeyword('settings.pages.appearance.chatFonts', 'Chat')
  ]
  const terminalKeywords = [
    ...translateSearchKeyword('auto.components.settings.appearance.search.96b4fb0064', 'terminal')
  ]

  return {
    global: {
      targetSectionId: 'appearance-font-global',
      title: t('settings.pages.appearance.globalFont', 'Global font'),
      description: t(
        'settings.pages.appearance.globalFontDescription',
        'Used for the interface, chat text and code in messages.'
      ),
      keywords: [
        ...fontKeywords,
        ...translateSearchKeyword('settings.appearance.fonts.keywordDefault', 'default'),
        'global font',
        '全局字体'
      ]
    },
    interface: {
      targetSectionId: 'appearance-font-interface',
      title: t('settings.appearance.fonts.interface', 'Interface font'),
      description: t(
        'settings.appearance.fonts.interfaceDescription',
        'Menus, sidebars and the rest of the Karas interface.'
      ),
      keywords: [
        ...fontKeywords,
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
      title: t('settings.pages.appearance.chatFont', 'Chat text'),
      description: t(
        'settings.appearance.chat.fontFamilyDescription',
        'Font used for messages, activity, and the message box.'
      ),
      keywords: [
        ...fontKeywords,
        ...chatKeywords,
        ...translateSearchKeyword('settings.appearance.fonts.chat', 'Chat font')
      ]
    },
    chatSize: {
      targetSectionId: 'chat-text-size',
      title: t('settings.pages.appearance.chatSize', 'Text size'),
      keywords: [...sizeKeywords, ...chatKeywords]
    },
    code: {
      targetSectionId: 'appearance-font-code',
      title: t('settings.pages.appearance.codeFont', 'Chat code'),
      description: t(
        'settings.appearance.fonts.codeDescription',
        'Code blocks, diffs, commands and tool output in chat.'
      ),
      keywords: [
        ...fontKeywords,
        ...chatKeywords,
        ...translateSearchKeyword('settings.appearance.fonts.code', 'Code font'),
        ...translateSearchKeyword('settings.appearance.fonts.keywordMonospace', 'monospace')
      ]
    },
    codeSize: {
      targetSectionId: 'chat-code-text-size',
      title: t('settings.pages.appearance.codeSize', 'Code size'),
      keywords: [
        ...sizeKeywords,
        ...chatKeywords,
        ...translateSearchKeyword('auto.components.settings.general.search.3ca5ab78a5', 'code')
      ]
    },
    matchTerminal: {
      targetSectionId: 'chat-match-terminal-interface',
      title: t('settings.pages.appearance.matchTerminal', 'Match terminal appearance'),
      description: t(
        'settings.pages.appearance.matchTerminalDescription',
        'Use terminal fonts, sizes and colors for messages and code.'
      ),
      keywords: [...chatKeywords, ...terminalKeywords]
    },
    chatLineHeight: {
      targetSectionId: 'chat-line-height',
      title: t('settings.pages.appearance.chatLineHeight', 'Text line height'),
      keywords: [...lineHeightKeywords, ...chatKeywords]
    },
    chatContrast: {
      targetSectionId: 'chat-contrast',
      title: t('settings.pages.appearance.chatContrast', 'Text contrast'),
      keywords: chatKeywords
    },
    terminal: {
      targetSectionId: 'appearance-font-terminal',
      title: t('settings.appearance.fonts.terminal', 'Terminal font'),
      description: t(
        'auto.components.settings.terminal.search.0acdc17891',
        'Default terminal font family for new panes and live updates.'
      ),
      keywords: [...fontKeywords, ...terminalKeywords]
    },
    terminalSize: {
      targetSectionId: 'appearance-terminal-font-size',
      title: t('settings.pages.appearance.terminalSize', 'Terminal size'),
      keywords: [...sizeKeywords, ...terminalKeywords]
    },
    terminalWeight: {
      targetSectionId: 'appearance-terminal-font-weight',
      title: t('settings.pages.appearance.terminalWeight', 'Font weight'),
      keywords: [...weightKeywords, ...terminalKeywords]
    },
    terminalBoldWeight: {
      targetSectionId: 'appearance-terminal-bold-weight',
      title: t('settings.pages.appearance.terminalBoldWeight', 'Bold weight'),
      keywords: [
        ...weightKeywords,
        ...terminalKeywords,
        ...translateSearchKeyword('auto.components.settings.editorTypography.boldKw', 'bold')
      ]
    },
    terminalLineHeight: {
      targetSectionId: 'appearance-terminal-line-height',
      title: t('auto.components.settings.TerminalAppearanceSection.d9c0df9673', 'Line height'),
      keywords: [...lineHeightKeywords, ...terminalKeywords]
    },
    terminalLigatures: {
      targetSectionId: 'appearance-terminal-ligatures',
      title: t('auto.components.settings.TerminalAppearanceSection.e4cccb139e', 'Font ligatures'),
      keywords: [...ligatureKeywords, ...terminalKeywords]
    },
    editor: {
      targetSectionId: 'appearance-font-editor',
      title: t('settings.appearance.fonts.editor', 'Editor font'),
      description: t(
        'auto.components.settings.EditorFontFamilySetting.description',
        'Font used by file editors and diff views, and by Markdown code when set. Leave empty to follow the terminal font.'
      ),
      keywords: [
        ...fontKeywords,
        ...translateSearchKeyword('auto.components.settings.general.search.e1ee631696', 'editor'),
        ...translateSearchKeyword('auto.components.settings.general.search.editorFontKw', 'font', {
          aliases: ['cjk']
        })
      ]
    },
    // The rows name themselves within the Editor accordion, so search keeps the full titles.
    editorSize: {
      ...editorEntries.fontSize,
      targetSectionId: GENERAL_SETTING_ANCHORS.fontSize,
      keywords: [
        ...editorEntries.fontSize.keywords,
        ...sizeKeywords,
        t('settings.pages.appearance.editorSize', 'Editor size')
      ]
    },
    editorWeight: {
      ...editorEntries.fontWeight,
      targetSectionId: GENERAL_SETTING_ANCHORS.fontWeight,
      keywords: [...editorEntries.fontWeight.keywords, ...weightKeywords]
    },
    editorLineHeight: {
      ...editorEntries.lineHeight,
      targetSectionId: GENERAL_SETTING_ANCHORS.lineHeight,
      keywords: [...editorEntries.lineHeight.keywords, ...lineHeightKeywords]
    },
    editorLigatures: {
      ...editorEntries.ligatures,
      targetSectionId: GENERAL_SETTING_ANCHORS.ligatures
    },
    smoothing: {
      ...editorEntries.fontSmoothing,
      targetSectionId: GENERAL_SETTING_ANCHORS.fontSmoothing,
      keywords: [
        ...editorEntries.fontSmoothing.keywords,
        t('settings.pages.appearance.codeSmoothing', 'Code font smoothing')
      ]
    }
  } satisfies Record<string, SettingsSearchEntry>
}

export type AppearanceFontEntries = ReturnType<typeof getAppearanceFontEntriesByKey>

export function getAppearanceFontAreaEntries(
  entries: AppearanceFontEntries
): Record<FontArea, SettingsSearchEntry[]> {
  return {
    interface: [entries.interface],
    chat: [
      entries.chat,
      entries.chatSize,
      entries.code,
      entries.codeSize,
      entries.matchTerminal,
      entries.chatLineHeight,
      entries.chatContrast
    ],
    terminal: [
      entries.terminal,
      entries.terminalSize,
      entries.terminalWeight,
      entries.terminalBoldWeight,
      entries.terminalLineHeight,
      entries.terminalLigatures
    ],
    editor: [
      entries.editor,
      entries.editorSize,
      entries.editorWeight,
      entries.editorLineHeight,
      entries.editorLigatures,
      // Font smoothing only exists on macOS, so search must not reveal a row that never renders.
      ...(isMacUserAgent() ? [entries.smoothing] : [])
    ]
  }
}

export function getAppearanceFontSearchEntries(t: Translate = translate): SettingsSearchEntry[] {
  const entries = getAppearanceFontEntriesByKey(t)
  return [entries.global, ...Object.values(getAppearanceFontAreaEntries(entries)).flat()]
}
