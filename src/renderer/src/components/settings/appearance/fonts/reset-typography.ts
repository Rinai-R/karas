import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import { getDefaultSettings } from '../../../../../../shared/orca-profiles/constants'
import {
  defaultTerminalFontFamily,
  defaultTerminalFontWeight
} from '../../../../../../shared/terminal/appearance/terminal-platform-defaults'
import { getRendererAppPlatform } from '@/app-shell/platform/renderer-app-platform'
import { writeNativeChatAppearance } from '../../../native-chat/appearance/native-chat-appearance-write'

/** Fonts, sizes, weights and spacing only: chat width, tool calls and themes keep the user's picks. */
export function resetTypography(updateSettings: (updates: Partial<GlobalSettings>) => void): void {
  const platform = getRendererAppPlatform()
  const defaults = getDefaultSettings('~')
  updateSettings({
    globalFontFamily: defaults.globalFontFamily,
    appFontFamily: defaults.appFontFamily,
    terminalFontFamily: defaultTerminalFontFamily(platform),
    terminalFontSize: defaults.terminalFontSize,
    terminalFontWeight: defaultTerminalFontWeight(platform),
    terminalFontWeightBold: defaults.terminalFontWeightBold,
    terminalLineHeight: defaults.terminalLineHeight,
    terminalLigatures: defaults.terminalLigatures,
    editorFontFamily: defaults.editorFontFamily,
    editorFontSize: defaults.editorFontSize,
    editorFontWeight: defaults.editorFontWeight,
    editorLineHeight: defaults.editorLineHeight,
    editorLigatures: defaults.editorLigatures,
    codeFontSmoothing: defaults.codeFontSmoothing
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
