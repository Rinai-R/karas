import type { NativeChatProviderChoices } from './native-chat-providers'

export type NativeChatAppearanceSettings = {
  /** Absent: the global font; without one, the system UI font or a chosen IDE font. */
  fontFamily?: string
  /** Absent: the global font; without one, the chat font. */
  codeFontFamily?: string
  /** Chat text size in px, 12–28; absent = 13. Explicit 14 was stored as absent before 13. */
  fontSize?: number
  /** Code text size in px, 10–24; absent = 12. */
  codeFontSize?: number
  /** Body prose line-height multiplier, 1.2–2.2; absent = 1.5 (20px at 13px). */
  lineHeight?: number
  /** Transcript and composer width; absent = comfortable (46rem). */
  width?: 'comfortable' | 'wide' | 'full'
  /** Custom dragged transcript/composer max width in px (520–2400); overrides preset width when set. */
  contentMaxWidthPx?: number
  /** Chat contrast, 50–150; absent = 100. */
  contrast?: number
  /** Follow the terminal interface font and theme; absent = false. */
  matchTerminalInterface?: boolean
  /** Which tool cards start open; absent = recent. */
  toolFlowMode?: NativeChatToolFlowMode
  /** Tool calls the recent mode keeps open, 1–20; absent = 2. */
  toolFlowRecentCount?: number
}

export const NATIVE_CHAT_TOOL_FLOW_MODES = ['expanded', 'running', 'recent', 'compact'] as const
export type NativeChatToolFlowMode = (typeof NATIVE_CHAT_TOOL_FLOW_MODES)[number]

export const NATIVE_CHAT_REASONING_DISPLAYS = ['collapsed', 'expanded', 'hidden'] as const
export type NativeChatReasoningDisplay = (typeof NATIVE_CHAT_REASONING_DISPLAYS)[number]

export type AgentDefaultSurface = 'chat' | 'terminal'

export type NativeChatGlobalSettings = {
  /** Unlisted agents follow this default; absent means terminal. */
  agentDefaultSurface?: AgentDefaultSurface
  /** A paired client saved agentDefaultSurface here, so a headless host's Terminal is a choice, not its untouched default. */
  agentDefaultSurfaceChosen?: boolean
  nativeChatAppearance?: NativeChatAppearanceSettings
  /** Off keeps chats unnamed without running a naming agent. Absent means on. */
  nativeChatAutoName?: boolean
  /** Antigravity chats name themselves with agy, on the chat's own sign-in. Absent means off. */
  antigravityChatNaming?: boolean
  /** Explicit per-agent overrides of the default surface. */
  nativeChatProviders?: NativeChatProviderChoices
  /** Own sends bring the latest into view; off keeps a reader who scrolled up in place. Absent means on. */
  nativeChatScrollToLatestOnSend?: boolean
  /** The changed-files card under each turn that edited files. Absent means on. */
  nativeChatTurnDiffSummary?: boolean
  /** Lines saying how CI went on a pull request the chat opened or pushed to. Absent means on. */
  nativeChatCiResultLines?: boolean
  /** A "New" line above what arrived while the reader was away. Absent follows the default below. */
  nativeChatMarkNewMessages?: boolean
  /** Markdown styled as it is typed in the chat composer; the text sent is unchanged. Absent means on. */
  nativeChatComposerMarkdown?: boolean
  /** The agent's suggested next prompt in an empty composer. Absent means on. */
  nativeChatPromptSuggestions?: boolean
  /** Optional computer, folder, branch and sign-in row under the composer. */
  nativeChatComposerDetails?: boolean
  /** The chat header's Continue in terminal button; off for new profiles, on for older ones. */
  nativeChatContinueInTerminalButton?: boolean
}

/** Not written into default settings, so flipping this reaches everyone who never chose. */
const NATIVE_CHAT_MARKS_NEW_MESSAGES_BY_DEFAULT = true

export function nativeChatMarksNewMessages(
  settings: { readonly nativeChatMarkNewMessages?: unknown } | null | undefined
): boolean {
  const value = settings?.nativeChatMarkNewMessages
  return typeof value === 'boolean' ? value : NATIVE_CHAT_MARKS_NEW_MESSAGES_BY_DEFAULT
}

/** Only explicit OFF keeps a reader's place on send. */
export function nativeChatScrollsToLatestOnSend(
  settings: { readonly nativeChatScrollToLatestOnSend?: unknown } | null | undefined
): boolean {
  return settings?.nativeChatScrollToLatestOnSend !== false
}

/** Only explicit OFF hides the per-turn changed-files card. */
export function nativeChatShowsTurnDiffSummary(
  settings: { readonly nativeChatTurnDiffSummary?: unknown } | null | undefined
): boolean {
  return settings?.nativeChatTurnDiffSummary !== false
}

/** Only explicit OFF hides CI result lines; the host keeps recording them either way. */
export function nativeChatShowsCiResultLines(
  settings: { readonly nativeChatCiResultLines?: unknown } | null | undefined
): boolean {
  return settings?.nativeChatCiResultLines !== false
}

export const MIN_NATIVE_CHAT_FONT_SIZE = 12
export const MAX_NATIVE_CHAT_FONT_SIZE = 28
export const DEFAULT_NATIVE_CHAT_FONT_SIZE = 13
export const MIN_NATIVE_CHAT_CODE_FONT_SIZE = 10
export const MAX_NATIVE_CHAT_CODE_FONT_SIZE = 24
export const DEFAULT_NATIVE_CHAT_CODE_FONT_SIZE = 12
export const DEFAULT_NATIVE_CHAT_LINE_HEIGHT = 1.5
export const MIN_NATIVE_CHAT_LINE_HEIGHT = 1.2
export const MAX_NATIVE_CHAT_LINE_HEIGHT = 2.2
export const MIN_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX = 520
export const MAX_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX = 2400
export const DEFAULT_NATIVE_CHAT_CONTRAST = 100
export const DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE: NativeChatToolFlowMode = 'recent'
export const MIN_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT = 1
export const MAX_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT = 20
export const DEFAULT_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT = 2

const APPEARANCE_SETTING_KEYS = new Set([
  'fontFamily',
  'codeFontFamily',
  'fontSize',
  'codeFontSize',
  'lineHeight',
  'width',
  'contentMaxWidthPx',
  'contrast',
  'matchTerminalInterface',
  'toolFlowMode',
  'toolFlowRecentCount'
])

export function clampNativeChatFontSize(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_NATIVE_CHAT_FONT_SIZE
  }
  return Math.min(MAX_NATIVE_CHAT_FONT_SIZE, Math.max(MIN_NATIVE_CHAT_FONT_SIZE, Math.round(value)))
}

function normalizeSize(value: unknown, min: number, max: number, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value)
    ? Math.min(max, Math.max(min, Math.round(value)))
    : fallback
}

export function resolveNativeChatToolFlowMode(value: unknown): NativeChatToolFlowMode {
  return (
    NATIVE_CHAT_TOOL_FLOW_MODES.find((mode) => mode === value) ?? DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE
  )
}

export function resolveNativeChatReasoningDisplay(value: unknown): NativeChatReasoningDisplay {
  return NATIVE_CHAT_REASONING_DISPLAYS.find((display) => display === value) ?? 'collapsed'
}

export function resolveNativeChatToolFlowRecentCount(value: unknown): number {
  return normalizeSize(
    value,
    MIN_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT,
    MAX_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT,
    DEFAULT_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT
  )
}

function normalizeLineHeight(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return DEFAULT_NATIVE_CHAT_LINE_HEIGHT
  }
  const rounded = Math.round(value * 100) / 100
  return Math.min(MAX_NATIVE_CHAT_LINE_HEIGHT, Math.max(MIN_NATIVE_CHAT_LINE_HEIGHT, rounded))
}

export function normalizeNativeChatAppearanceSettings(
  value: unknown
): NativeChatAppearanceSettings | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) {
    return undefined
  }
  const fontFamily =
    'fontFamily' in value && typeof value.fontFamily === 'string' ? value.fontFamily.trim() : ''
  const codeFontFamily =
    'codeFontFamily' in value && typeof value.codeFontFamily === 'string'
      ? value.codeFontFamily.trim()
      : ''
  const fontSize = normalizeSize(
    'fontSize' in value ? value.fontSize : undefined,
    MIN_NATIVE_CHAT_FONT_SIZE,
    MAX_NATIVE_CHAT_FONT_SIZE,
    DEFAULT_NATIVE_CHAT_FONT_SIZE
  )
  const codeFontSize = normalizeSize(
    'codeFontSize' in value ? value.codeFontSize : undefined,
    MIN_NATIVE_CHAT_CODE_FONT_SIZE,
    MAX_NATIVE_CHAT_CODE_FONT_SIZE,
    DEFAULT_NATIVE_CHAT_CODE_FONT_SIZE
  )
  const lineHeight = normalizeLineHeight('lineHeight' in value ? value.lineHeight : undefined)
  const contrast = normalizeSize('contrast' in value ? value.contrast : undefined, 50, 150, 100)
  const matchTerminalInterface =
    'matchTerminalInterface' in value && value.matchTerminalInterface === true
  const width =
    'width' in value && (value.width === 'wide' || value.width === 'full') ? value.width : undefined
  const rawContentMaxWidthPx = 'contentMaxWidthPx' in value ? value.contentMaxWidthPx : undefined
  const contentMaxWidthPx =
    typeof rawContentMaxWidthPx === 'number' && Number.isFinite(rawContentMaxWidthPx)
      ? Math.min(
          MAX_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX,
          Math.max(MIN_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX, Math.round(rawContentMaxWidthPx))
        )
      : undefined
  const toolFlowMode = resolveNativeChatToolFlowMode(
    'toolFlowMode' in value ? value.toolFlowMode : undefined
  )
  const toolFlowRecentCount = resolveNativeChatToolFlowRecentCount(
    'toolFlowRecentCount' in value ? value.toolFlowRecentCount : undefined
  )
  const normalized: NativeChatAppearanceSettings = {
    ...Object.fromEntries(
      Object.entries(value).filter(([key]) => !APPEARANCE_SETTING_KEYS.has(key))
    ),
    ...(fontFamily ? { fontFamily } : {}),
    ...(codeFontFamily ? { codeFontFamily } : {}),
    ...(fontSize !== DEFAULT_NATIVE_CHAT_FONT_SIZE ? { fontSize } : {}),
    ...(codeFontSize !== DEFAULT_NATIVE_CHAT_CODE_FONT_SIZE ? { codeFontSize } : {}),
    ...(lineHeight !== DEFAULT_NATIVE_CHAT_LINE_HEIGHT ? { lineHeight } : {}),
    ...(width ? { width } : {}),
    ...(contentMaxWidthPx !== undefined ? { contentMaxWidthPx } : {}),
    ...(contrast !== DEFAULT_NATIVE_CHAT_CONTRAST ? { contrast } : {}),
    ...(matchTerminalInterface ? { matchTerminalInterface } : {}),
    ...(toolFlowMode !== DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE ? { toolFlowMode } : {}),
    ...(toolFlowRecentCount !== DEFAULT_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT
      ? { toolFlowRecentCount }
      : {})
  }
  return Object.keys(normalized).length ? normalized : undefined
}

export type ResolvedNativeChatAppearanceSettings = Omit<
  Required<NativeChatAppearanceSettings>,
  'contentMaxWidthPx'
> & {
  contentMaxWidthPx: number | undefined
}

export function resolveNativeChatAppearanceSettings(
  value: unknown
): ResolvedNativeChatAppearanceSettings {
  const normalized = normalizeNativeChatAppearanceSettings(value)
  return {
    fontFamily: normalized?.fontFamily ?? '',
    codeFontFamily: normalized?.codeFontFamily ?? '',
    fontSize: normalized?.fontSize ?? DEFAULT_NATIVE_CHAT_FONT_SIZE,
    codeFontSize: normalized?.codeFontSize ?? DEFAULT_NATIVE_CHAT_CODE_FONT_SIZE,
    lineHeight: normalized?.lineHeight ?? DEFAULT_NATIVE_CHAT_LINE_HEIGHT,
    width: normalized?.width ?? 'comfortable',
    contentMaxWidthPx: normalized?.contentMaxWidthPx,
    contrast: normalized?.contrast ?? DEFAULT_NATIVE_CHAT_CONTRAST,
    matchTerminalInterface: normalized?.matchTerminalInterface ?? false,
    toolFlowMode: normalized?.toolFlowMode ?? DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE,
    toolFlowRecentCount:
      normalized?.toolFlowRecentCount ?? DEFAULT_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT
  }
}

/** Effective prose, code and line-height sizes, honoring Match terminal interface. */
export function resolveNativeChatFontSizes(
  settings:
    | {
        readonly nativeChatAppearance?: NativeChatAppearanceSettings
        readonly terminalFontSize?: number
      }
    | null
    | undefined
): { fontSize: number; codeFontSize: number; lineHeightPx: number; matching: boolean } {
  const normalized = normalizeNativeChatAppearanceSettings(settings?.nativeChatAppearance)
  const appearance = resolveNativeChatAppearanceSettings(settings?.nativeChatAppearance)
  const matching = appearance.matchTerminalInterface
  const terminalFontSize = settings?.terminalFontSize ?? 14
  const fontSize = matching ? terminalFontSize : appearance.fontSize
  const scaledCodeFontSize = Math.min(
    MAX_NATIVE_CHAT_CODE_FONT_SIZE,
    Math.max(MIN_NATIVE_CHAT_CODE_FONT_SIZE, fontSize - 1)
  )
  const codeFontSize = matching
    ? terminalFontSize
    : (normalized?.codeFontSize ?? scaledCodeFontSize)
  return {
    fontSize,
    codeFontSize,
    lineHeightPx: Math.round((fontSize * 20) / DEFAULT_NATIVE_CHAT_FONT_SIZE),
    matching
  }
}

export function resolveNativeChatContentWidth(
  appearance: Pick<ResolvedNativeChatAppearanceSettings, 'width' | 'contentMaxWidthPx'>
): { maxWidthPx: number; fallbackColumnPx: number; cssValue: string } {
  const { width, contentMaxWidthPx: custom } = appearance
  if (custom !== undefined) {
    return { maxWidthPx: custom, fallbackColumnPx: custom, cssValue: `${custom}px` }
  }
  if (width === 'full') {
    return { maxWidthPx: Number.POSITIVE_INFINITY, fallbackColumnPx: 736, cssValue: '100%' }
  }
  if (width === 'wide') {
    return { maxWidthPx: 960, fallbackColumnPx: 960, cssValue: '60rem' }
  }
  return { maxWidthPx: 736, fallbackColumnPx: 736, cssValue: '46rem' }
}

export function resetNativeChatAppearanceSettings(
  appearance: NativeChatAppearanceSettings | undefined
): NativeChatAppearanceSettings | undefined {
  return normalizeNativeChatAppearanceSettings(
    Object.fromEntries(
      Object.entries(appearance ?? {}).filter(([key]) => !APPEARANCE_SETTING_KEYS.has(key))
    )
  )
}

/** Only explicit OFF stops this client asking for, and showing, suggested next prompts. */
export function nativeChatShowsPromptSuggestions(
  settings: { readonly nativeChatPromptSuggestions?: unknown } | null | undefined
): boolean {
  return settings?.nativeChatPromptSuggestions !== false
}
