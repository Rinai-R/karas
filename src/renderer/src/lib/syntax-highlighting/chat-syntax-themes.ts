import dracula from '@pierre/highlights/themes/dracula'
import lightPlus from '@pierre/highlights/themes/light-plus'
import type { Theme } from '@pierre/highlights/core'

/** Single source of truth for native-chat syntax highlighting (diffs, tool flow, markdown fences). */
export const CHAT_SYNTAX_LIGHT_THEME_ID = 'karas-chat-light-plus'
export const CHAT_SYNTAX_DARK_THEME_ID = 'karas-chat-dracula'

function withSyntaxColors(theme: Theme, colors: Record<string, string>): Theme {
  const syntax = { ...theme.style.syntax }
  for (const [scope, color] of Object.entries(colors)) {
    const style = syntax[scope]
    syntax[scope] = typeof style === 'string' ? color : { ...style, color }
  }
  return { ...theme, style: { ...theme.style, syntax } }
}

// Pierre treats shell commands as functions and groups flags, bare paths and arguments as variables.
export const CHAT_SYNTAX_THEMES: Readonly<{ light: Theme; dark: Theme }> = {
  light: withSyntaxColors(lightPlus, {
    keyword: '#963880',
    operator: '#963880',
    function: '#09745b',
    type: '#11597e',
    'type.builtin': '#11597e',
    number: '#6e46ab',
    string: '#8e510e',
    variable: '#104da0',
    comment: '#416d4a'
  }),
  dark: withSyntaxColors(dracula, {
    variable: '#8be9fd',
    comment: '#95a5d6'
  })
}
