import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { translateSearchKeyword } from '../../search/settings-search-keywords'
import type { SettingsSearchEntry } from '../../search/settings-search'
import { formatPrimaryShortcutLabel } from '@/lib/keyboard/useShortcutLabel'

export function chatTerminalControlledHint(t: Translate = translate): string {
  return t('settings.appearance.chat.terminalControlledHint', 'Set by terminal interface.')
}

export function chatTerminalControlledTooltip(t: Translate = translate): string {
  return t(
    'settings.appearance.chat.terminalControlledTooltip',
    'Matching your terminal interface. Turn off Match terminal interface to change this.'
  )
}

export const getChatContrastEntriesByKey = createLocalizedCatalog(
  () =>
    ({
      matchTerminalInterface: {
        title: translate(
          'settings.appearance.chat.matchTerminalInterface',
          'Match terminal interface'
        ),
        description: translate(
          'settings.appearance.chat.matchTerminalInterfaceDescription',
          "Use your terminal interface's font and colors for the whole chat. Stays in sync if you change your terminal theme later."
        ),
        targetSectionId: 'chat-match-terminal-interface'
      },
      contrast: {
        title: translate('settings.appearance.chat.contrast', 'Contrast'),
        description: translate(
          'settings.appearance.chat.contrastDescription',
          'How bright chat text is against the background. The right end matches the older, brighter look.'
        ),
        targetSectionId: 'chat-contrast'
      }
    }) satisfies Record<string, SettingsSearchEntry>
)

function getChatContrastSearchEntries(): SettingsSearchEntry[] {
  return Object.values(getChatContrastEntriesByKey())
}

export const getChatLayoutTitle = (t: Translate = translate): string =>
  t('settings.pages.chat.layoutTitle', 'Conversation layout')

export const getChatTypographyTitle = (t: Translate = translate): string =>
  t('settings.pages.chat.fontsTypography', 'Fonts & typography')

export const getChatLayoutEntriesByKey = createLocalizedCatalog(
  () =>
    ({
      width: {
        targetSectionId: 'chat-width',
        title: translate('settings.pages.chat.contentWidth', 'Content width'),
        description: translate(
          'settings.appearance.chat.widthDescription',
          'How wide messages and the message box can grow in a wide pane.'
        ),
        keywords: [
          translate('settings.appearance.chat.title', 'Chat UI'),
          ...getChatWidthOptions().map((option) => option.label)
        ]
      },
      toolCalls: {
        targetSectionId: 'chat-tool-flow',
        title: translate('settings.appearance.chat.toolFlow', 'Tool calls'),
        description: translate(
          'settings.appearance.chat.toolFlowDescription',
          'Which tool call cards start open in the transcript.'
        ),
        keywords: translateSearchKeyword('components.native-chat.toolFlow.label', 'Tool flow')
      },
      reasoning: {
        targetSectionId: 'chat-reasoning-display',
        title: translate('settings.pages.chat.reasoning', 'Reasoning'),
        keywords: ['thinking', 'thoughts', '思考', '推理']
      }
    }) satisfies Record<string, SettingsSearchEntry>
)

const getChatAppearanceCatalog = createLocalizedCatalog(
  () =>
    ({
      textSize: {
        targetSectionId: 'chat-text-size',
        title: translate('settings.appearance.chat.textSize', 'Text size'),
        keywords: [
          ...translateSearchKeyword('settings.appearance.chat.title', 'Chat UI'),
          ...translateSearchKeyword(
            'auto.components.settings.terminal.search.8afdce471f',
            'Font size'
          ),
          ...translateSearchKeyword(
            'auto.components.settings.developer.permissions.search.08f8039ca9',
            'accessibility'
          ),
          ...translateSearchKeyword('auto.components.settings.appearance.search.3ae5de6101', 'zoom')
        ]
      },
      codeTextSize: {
        targetSectionId: 'chat-code-text-size',
        title: translate('settings.appearance.chat.codeTextSize', 'Code text size'),
        description: translate(
          'settings.appearance.chat.codeTextSizeDescription',
          'Code blocks, inline code, commands and tool output.'
        ),
        keywords: [
          ...translateSearchKeyword('settings.appearance.chat.title', 'Chat UI'),
          ...translateSearchKeyword(
            'auto.components.settings.terminal.search.8afdce471f',
            'Font size'
          )
        ]
      },
      lineHeight: {
        targetSectionId: 'chat-line-height',
        title: translate('settings.appearance.chat.lineHeight', 'Line height'),
        description: translate(
          'settings.appearance.chat.lineHeightDescription',
          'Line spacing for message paragraphs and lists.'
        ),
        keywords: [
          translate('settings.appearance.chat.title', 'Chat UI'),
          ...translateSearchKeyword(
            'settings.appearance.chat.lineHeightKeywordLineHeight',
            'line height'
          ),
          ...translateSearchKeyword(
            'settings.appearance.chat.lineHeightKeywordLineSpacing',
            'line spacing'
          ),
          ...translateSearchKeyword('settings.appearance.chat.lineHeightKeywordLeading', 'leading')
        ]
      },
      recentToolCalls: {
        targetSectionId: 'chat-tool-flow-recent-count',
        title: translate('settings.appearance.chat.toolFlowRecentCount', 'Open recent calls'),
        description: translate(
          'settings.appearance.chat.toolFlowRecentCountDescription',
          'How many of the latest tool calls stay open while a reply runs. They fold when it finishes.'
        )
      },
      reset: {
        targetSectionId: 'chat-reset',
        title: translate('settings.appearance.chat.resetAppearance', 'Reset chat appearance'),
        description: translate(
          'settings.appearance.chat.resetDescription',
          'Restore the defaults above.'
        ),
        keywords: translateSearchKeyword('settings.appearance.chat.resetKeyword', 'reset')
      }
    }) satisfies Record<string, SettingsSearchEntry>
)

export function getChatAppearanceEntriesByKey(
  shortcuts?: { increase: string; decrease: string },
  t: Translate = translate
) {
  const entries = getChatAppearanceCatalog()
  return {
    ...entries,
    textSize: {
      ...entries.textSize,
      description: t(
        'settings.appearance.chat.textSizeDescription',
        'Messages, tool activity and the message box. {{increase}} / {{decrease}} in a chat change this too.',
        {
          increase: shortcuts?.increase ?? formatPrimaryShortcutLabel('zoom.in'),
          decrease: shortcuts?.decrease ?? formatPrimaryShortcutLabel('zoom.out')
        }
      )
    }
  }
}

export function getChatTypographySearchEntries(t: Translate = translate): SettingsSearchEntry[] {
  return [
    { title: getChatTypographyTitle(t), targetSectionId: 'chat-typography' },
    ...Object.values(getChatAppearanceEntriesByKey(undefined, t)),
    ...getChatContrastSearchEntries()
  ]
}

export function getChatAppearanceSearchEntries(t: Translate = translate): SettingsSearchEntry[] {
  return [
    { title: getChatLayoutTitle(t), targetSectionId: 'chat-appearance' },
    ...Object.values(getChatLayoutEntriesByKey()),
    ...getChatTypographySearchEntries(t)
  ]
}

export function getChatWidthOptions(t: Translate = translate) {
  return [
    {
      value: 'comfortable',
      label: t('settings.appearance.chat.comfortable', 'Comfortable')
    },
    { value: 'wide', label: t('settings.pages.chat.widthWide', 'Wide') },
    { value: 'full', label: t('settings.appearance.chat.full', 'Full') }
  ] as const
}
