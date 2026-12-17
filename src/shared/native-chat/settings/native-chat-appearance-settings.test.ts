import { describe, expect, it } from 'vitest'
import {
  normalizeNativeChatAppearanceSettings,
  resetNativeChatAppearanceSettings,
  resolveNativeChatAppearanceSettings,
  resolveNativeChatFontSizes
} from './native-chat-appearance-settings'

describe('native chat appearance lineHeight persistence', () => {
  it('omits the default and clamps, rounds, and rejects invalid values', () => {
    expect(normalizeNativeChatAppearanceSettings({ lineHeight: 1.5 })).toBeUndefined()
    expect(normalizeNativeChatAppearanceSettings({ lineHeight: 1.504 })).toBeUndefined()
    expect(normalizeNativeChatAppearanceSettings({ lineHeight: Number.NaN })).toBeUndefined()
    expect(
      normalizeNativeChatAppearanceSettings({ lineHeight: Number.POSITIVE_INFINITY })
    ).toBeUndefined()
    expect(normalizeNativeChatAppearanceSettings({ lineHeight: '1.8' })).toBeUndefined()

    expect(normalizeNativeChatAppearanceSettings({ lineHeight: 0.5 })).toEqual({ lineHeight: 1.2 })
    expect(normalizeNativeChatAppearanceSettings({ lineHeight: 4 })).toEqual({ lineHeight: 2.2 })
    expect(normalizeNativeChatAppearanceSettings({ lineHeight: 1.666 })).toEqual({
      lineHeight: 1.67
    })
  })

  it('resolves defaults and resets lineHeight while keeping unknown future keys', () => {
    expect(resolveNativeChatAppearanceSettings(undefined).lineHeight).toBe(1.5)
    expect(resolveNativeChatAppearanceSettings({ lineHeight: 1.8 }).lineHeight).toBe(1.8)

    const withFutureKey = normalizeNativeChatAppearanceSettings({
      lineHeight: 1.8,
      fontSize: 15,
      futureSetting: 'keep'
    })
    expect(withFutureKey).toEqual({
      lineHeight: 1.8,
      fontSize: 15,
      futureSetting: 'keep'
    })
    expect(resetNativeChatAppearanceSettings(withFutureKey)).toEqual({
      futureSetting: 'keep'
    })
  })

  it('normalizes, clamps, resolves, and resets contentMaxWidthPx', () => {
    expect(resolveNativeChatAppearanceSettings(undefined).contentMaxWidthPx).toBeUndefined()
    expect(normalizeNativeChatAppearanceSettings({ contentMaxWidthPx: 1080.4 })).toEqual({
      contentMaxWidthPx: 1080
    })
    expect(normalizeNativeChatAppearanceSettings({ contentMaxWidthPx: 300 })).toEqual({
      contentMaxWidthPx: 520
    })
    expect(normalizeNativeChatAppearanceSettings({ contentMaxWidthPx: 4000 })).toEqual({
      contentMaxWidthPx: 2400
    })
    expect(resolveNativeChatAppearanceSettings({ contentMaxWidthPx: 1120 }).contentMaxWidthPx).toBe(
      1120
    )
    expect(
      resetNativeChatAppearanceSettings({ contentMaxWidthPx: 1120, width: 'wide' })
    ).toBeUndefined()
  })

  it('normalizes, clamps, resolves, and resets the tool flow mode and recent count', () => {
    expect(resolveNativeChatAppearanceSettings(undefined)).toMatchObject({
      toolFlowMode: 'recent',
      toolFlowRecentCount: 2
    })
    expect(
      normalizeNativeChatAppearanceSettings({ toolFlowMode: 'recent', toolFlowRecentCount: 2 })
    ).toBeUndefined()
    expect(normalizeNativeChatAppearanceSettings({ toolFlowMode: 'open' })).toBeUndefined()
    expect(normalizeNativeChatAppearanceSettings({ toolFlowRecentCount: '5' })).toBeUndefined()
    expect(
      normalizeNativeChatAppearanceSettings({ toolFlowRecentCount: Number.NaN })
    ).toBeUndefined()
    expect(normalizeNativeChatAppearanceSettings({ toolFlowMode: 'running' })).toEqual({
      toolFlowMode: 'running'
    })
    expect(normalizeNativeChatAppearanceSettings({ toolFlowRecentCount: 0 })).toEqual({
      toolFlowRecentCount: 1
    })
    expect(normalizeNativeChatAppearanceSettings({ toolFlowRecentCount: 50 })).toEqual({
      toolFlowRecentCount: 20
    })
    expect(normalizeNativeChatAppearanceSettings({ toolFlowRecentCount: 6.6 })).toEqual({
      toolFlowRecentCount: 7
    })
    expect(
      resolveNativeChatAppearanceSettings({ toolFlowMode: 'compact', toolFlowRecentCount: 9 })
    ).toMatchObject({ toolFlowMode: 'compact', toolFlowRecentCount: 9 })
    expect(
      resetNativeChatAppearanceSettings({ toolFlowMode: 'expanded', toolFlowRecentCount: 9 })
    ).toBeUndefined()
  })

  it('scales codeFontSize with fontSize unless explicitly overridden', () => {
    expect(resolveNativeChatFontSizes(undefined)).toMatchObject({
      fontSize: 13,
      codeFontSize: 12
    })
    expect(resolveNativeChatFontSizes({ nativeChatAppearance: { fontSize: 16 } })).toMatchObject({
      fontSize: 16,
      codeFontSize: 15
    })
    expect(
      resolveNativeChatFontSizes({ nativeChatAppearance: { fontSize: 16, codeFontSize: 13 } })
    ).toMatchObject({
      fontSize: 16,
      codeFontSize: 13
    })
  })
})
