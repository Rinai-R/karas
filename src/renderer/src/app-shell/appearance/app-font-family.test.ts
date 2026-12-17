import { describe, expect, it } from 'vitest'
import { buildAppFontFamily } from './app-font-family'

const SYSTEM =
  '-apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", system-ui, sans-serif'

describe('buildAppFontFamily', () => {
  it('leaves a keyword bare and lists each fallback the setting does not name', () => {
    expect(buildAppFontFamily('')).toBe(SYSTEM)
    expect(buildAppFontFamily('segoe ui')).toBe(
      '"segoe ui", -apple-system, BlinkMacSystemFont, "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", system-ui, sans-serif'
    )
    expect(buildAppFontFamily('system-ui')).toBe(
      'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", sans-serif'
    )
  })
})
