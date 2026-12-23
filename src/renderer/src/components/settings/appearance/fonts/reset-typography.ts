import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import { DEFAULT_TERMINAL_FONT_WEIGHT_BOLD } from '../../../../../../shared/terminal/appearance/terminal-fonts'
import {
  defaultTerminalFontFamily,
  defaultTerminalFontWeight
} from '../../../../../../shared/terminal/appearance/terminal-platform-defaults'
import { getRendererAppPlatform } from '@/app-shell/platform/renderer-app-platform'
import { writeNativeChatAppearance } from '../../../native-chat/appearance/native-chat-appearance-write'

/** Fonts, sizes, weights and spacing only: chat width, tool calls and themes keep the user's picks. */
export function resetTypography(updateSettings: (updates: Partial<GlobalSettings>) => void): void {
  const platform = getRendererAppPlatform()
  updateSettings({
    globalFontFamily: '',
    appFontFamily: '',
    terminalFontFamily: defaultTerminalFontFamily(platform),
    terminalFontSize: 14,
    terminalFontWeight: defaultTerminalFontWeight(platform),
    terminalFontWeightBold: DEFAULT_TERMINAL_FONT_WEIGHT_BOLD,
    terminalLineHeight: 1.4,
    terminalLigatures: 'auto',
    editorFontFamily: '',
    editorFontSize: undefined,
    editorFontWeight: undefined,
    editorLineHeight: undefined,
    editorLigatures: undefined,
    codeFontSmoothing: undefined
  })
  void writeNativeChatAppearance(
    (current) => ({
      ...current,
      fontFamily: undefined,
      codeFontFamily: undefined,
      fontSize: undefined,
      codeFontSize: undefined,
      lineHeight: undefined,
      contrast: undefined,
      matchTerminalInterface: undefined
    }),
    updateSettings
  )
}
