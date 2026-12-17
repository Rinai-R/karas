import type { GlobalSettings } from '../../settings/global-settings-types'
import { DEFAULT_APP_FONT_FAMILY } from '../../app-lifecycle/appearance/app-font-family'
import { isPluginFontFamilyOf } from '../contributions/plugin-font-contribution'
import { defaultTerminalFontFamily } from '../../terminal/appearance/terminal-platform-defaults'

/** Font choices that named a removed plugin's family go back to their defaults. */
export function pluginFontSettingsAfterRemoval(
  settings: Pick<
    GlobalSettings,
    | 'globalFontFamily'
    | 'appFontFamily'
    | 'terminalFontFamily'
    | 'editorFontFamily'
    | 'nativeChatAppearance'
  >,
  pluginKey: string
): Partial<GlobalSettings> {
  const update: Partial<GlobalSettings> = {}
  if (isPluginFontFamilyOf(settings.globalFontFamily, pluginKey)) {
    update.globalFontFamily = ''
  }
  if (isPluginFontFamilyOf(settings.appFontFamily, pluginKey)) {
    update.appFontFamily = DEFAULT_APP_FONT_FAMILY
  }
  if (isPluginFontFamilyOf(settings.terminalFontFamily, pluginKey)) {
    update.terminalFontFamily = defaultTerminalFontFamily()
  }
  if (isPluginFontFamilyOf(settings.editorFontFamily, pluginKey)) {
    update.editorFontFamily = ''
  }
  const chat = settings.nativeChatAppearance
  if (
    chat &&
    (isPluginFontFamilyOf(chat.fontFamily, pluginKey) ||
      isPluginFontFamilyOf(chat.codeFontFamily, pluginKey))
  ) {
    update.nativeChatAppearance = {
      ...chat,
      fontFamily: isPluginFontFamilyOf(chat.fontFamily, pluginKey) ? undefined : chat.fontFamily,
      codeFontFamily: isPluginFontFamilyOf(chat.codeFontFamily, pluginKey)
        ? undefined
        : chat.codeFontFamily
    }
  }
  return update
}
