import { createContext, useContext, useMemo } from 'react'

const dark = {
  /** How much larger than normal the text of conversations is. */
  text: 1,
  bgPanel: '#1A202C',
  bgRaised: '#252C3A',
  borderSubtle: 'rgba(220, 232, 255, 0.09)',
  separator: 'rgba(220, 232, 255, 0.07)',
  sheetSurface: '#171C26',
  sheetGroup: 'rgba(32, 39, 51, 0.90)',
  backdropTop: '#181D26',
  backdropBottom: '#11141B',
  backdropGlow: '#789ADA',
  translucentFill: 'rgba(130, 148, 178, 0.28)',
  glassVeil: 'rgba(32, 39, 51, 0.72)',
  glassRim: '#dce8ff14',
  iconWellFill: 'rgba(220, 232, 255, 0.08)',
  composerSurface: '#1E2634',
  composerControl: '#273144',
  floatingCardBorder: 'rgba(220, 232, 255, 0.16)',
  answerCardSurface: '#1E2634',
  answerCardBorder: 'rgba(220, 232, 255, 0.16)',
  answerCardInset: '#141923',
  answerCardRow: '#263042',
  answerCardTextSecondary: '#B7C2D4',
  answerCardDestructiveText: '#ff8080',
  chatUserSurface: '#232D3F',
  chatUserBorder: 'rgba(220, 232, 255, 0.12)',
  chatCanvas: '#141821',
  chatPanel: '#11161E',
  inlineCodeSurface: 'rgba(127, 178, 229, 0.06)',
  inlineCodeText: '#9FC5F8',
  textPrimary: '#E6EBF3',
  textSecondary: '#9EA8B8',
  textMuted: '#788498',
  surfaceBright: '#E6EBF3',
  onCreateActionFill: '#141922',
  actionFill: '#B2C9F4',
  onActionFill: '#172036',
  actionText: '#A5C1FF',
  wellInk: '#CED8E8',
  statusGreen: '#86efac',
  agentWorking: '#eab308',
  agentDone: '#10b981',
  agentQuestion: '#f97316',
  agentQuestionText: '#fdba74',
  agentQuestionTint: 'rgba(249, 115, 22, 0.12)',
  statusRed: '#ff6568',
  chatDiffAdded: '#a5ccac',
  chatDiffRemoved: '#d68273',
  isDark: true
}

export type Theme = typeof dark

const light: Theme = {
  text: 1,
  bgPanel: '#F7F9FC',
  bgRaised: '#E4EAF3',
  borderSubtle: 'rgba(15, 23, 42, 0.08)',
  separator: 'rgba(15, 23, 42, 0.07)',
  sheetSurface: '#EEF2F8',
  sheetGroup: 'rgba(255, 255, 255, 0.82)',
  backdropTop: '#EBF0F7',
  backdropBottom: '#F4F6FA',
  backdropGlow: '#C4D8F8',
  translucentFill: 'rgba(21, 32, 54, 0.12)',
  glassVeil: 'rgba(255, 255, 255, 0.60)',
  glassRim: '#ffffffd9',
  iconWellFill: 'rgba(21, 32, 54, 0.055)',
  composerSurface: '#FFFFFF',
  composerControl: '#E9EEF6',
  floatingCardBorder: 'rgba(15, 23, 42, 0.13)',
  answerCardSurface: '#FFFFFF',
  answerCardBorder: 'rgba(15, 23, 42, 0.13)',
  answerCardInset: '#EEF2F8',
  answerCardRow: '#E5ECF6',
  answerCardTextSecondary: '#4B5565',
  answerCardDestructiveText: '#c10012',
  chatUserSurface: '#E7EEF7',
  chatUserBorder: 'rgba(15, 23, 42, 0.06)',
  chatCanvas: '#F6F8FB',
  chatPanel: '#EFF3F9',
  inlineCodeSurface: 'rgba(43, 90, 140, 0.06)',
  inlineCodeText: '#25568A',
  textPrimary: '#151B26',
  textSecondary: '#4B5565',
  textMuted: '#727D90',
  surfaceBright: '#1B2433',
  onCreateActionFill: '#F8FAFC',
  actionFill: '#46639D',
  onActionFill: '#FFFFFF',
  actionText: '#365BAF',
  wellInk: '#43546B',
  statusGreen: '#147638',
  agentWorking: '#a16207',
  agentDone: '#147638',
  agentQuestion: '#ea580c',
  agentQuestionText: '#c2410c',
  agentQuestionTint: 'rgba(234, 88, 12, 0.12)',
  statusRed: '#e40014',
  chatDiffAdded: '#415a0b',
  chatDiffRemoved: '#7c0808',
  isDark: false
}

export const themes = { dark, light }

export const ThemeContext = createContext<Theme>(dark)

export const useTheme = (): Theme => useContext(ThemeContext)

/** Styles that depend on the theme. `make` has to be the same function each time. */
export function useStyles<T>(make: (theme: Theme) => T): T {
  const theme = useTheme()
  return useMemo(() => make(theme), [theme, make])
}

/** A color of the theme, see-through to this degree. Takes `#rrggbb`. */
export function faint(color: string, opacity: number): string {
  return color.slice(0, 7) + Math.round(opacity * 255).toString(16).padStart(2, '0')
}
