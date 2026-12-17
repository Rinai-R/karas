/** The bundled interface font older profiles stored as their default; it now means the system font. */
export const LEGACY_DEFAULT_APP_FONT_FAMILY = 'Geist'

/** Native interface fonts only: San Francisco on macOS, Segoe UI on Windows, the desktop's UI font on Linux. */
export const SYSTEM_UI_FONT_FALLBACKS = [
  '-apple-system',
  'BlinkMacSystemFont',
  'Segoe UI',
  'system-ui',
  'sans-serif'
] as const
