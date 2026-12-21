import dracula from '@pierre/highlights/themes/dracula'
import lightPlus from '@pierre/highlights/themes/light-plus'
import type { Theme } from '@pierre/highlights/core'

/** Single source of truth for native-chat syntax highlighting (diffs, tool flow, markdown fences). */
export const CHAT_SYNTAX_LIGHT_THEME_ID = 'karas-chat-light-plus'
export const CHAT_SYNTAX_DARK_THEME_ID = 'karas-chat-dracula'

export const CHAT_SYNTAX_THEMES: Readonly<{ light: Theme; dark: Theme }> = {
  light: lightPlus,
  dark: dracula
}
