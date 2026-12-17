/** The bundled interface font older profiles stored as their default; it now means the system font. */
export const LEGACY_DEFAULT_APP_FONT_FAMILY = 'Geist'

/** Native interface fonts only: San Francisco + PingFang on macOS, Segoe UI + YaHei on Windows,
 *  the desktop's UI font on Linux. CJK faces are named so Chinese never lands on a random fallback. */
export const SYSTEM_UI_FONT_FALLBACKS = [
  '-apple-system',
  'BlinkMacSystemFont',
  'Segoe UI',
  'PingFang SC',
  'Hiragino Sans GB',
  'Microsoft YaHei',
  'system-ui',
  'sans-serif'
] as const
