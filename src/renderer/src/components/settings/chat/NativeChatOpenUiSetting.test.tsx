// @vitest-environment happy-dom

import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { setRendererUiLanguage } from '@/i18n/i18n'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import { NativeChatInlineVisualsSetting } from './NativeChatInlineVisualsSetting'
import { NativeChatOpenUiSetting } from './NativeChatOpenUiSetting'
import { getChatOpenUiSearchEntry } from './chat-openui-search'
import { matchesSettingsSearch } from '../search/settings-search'

const state = vi.hoisted(() => ({ settingsSearchQuery: '' }))
vi.mock('@/store/use-app-store-keys', () => ({
  useAppStoreKey: () => state.settingsSearchQuery
}))
vi.mock('@/store/retained-views/app-state-view', () => ({
  useAppStateValue: () => state.settingsSearchQuery
}))

afterEach(async () => {
  cleanup()
  state.settingsSearchQuery = ''
  await setRendererUiLanguage('en')
})

it('keeps HTML enabled by default and only changes the selected capability', () => {
  const settings = getDefaultSettings('/tmp/openui-settings')
  expect(settings.nativeChatOpenUi).toBe(false)
  const updateSettings = vi.fn()
  const rows = (openUi: boolean | undefined, html: boolean) => {
    const props = {
      settings: { ...settings, nativeChatOpenUi: openUi, nativeChatInlineVisuals: html },
      updateSettings
    }
    return (
      <>
        <NativeChatInlineVisualsSetting {...props} />
        <NativeChatOpenUiSetting {...props} />
      </>
    )
  }
  const { rerender } = render(rows(undefined, true))
  const cards = screen.getByRole('switch', { name: 'Toggle OpenUI cards' })
  const html = screen.getByRole('switch', { name: 'Toggle inline visuals' })
  expect(cards.getAttribute('aria-checked')).toBe('false')
  expect(html.getAttribute('aria-checked')).toBe('true')
  fireEvent.click(cards)
  expect(updateSettings).toHaveBeenCalledWith({ nativeChatOpenUi: true })
  rerender(rows(true, false))
  expect(cards.getAttribute('aria-checked')).toBe('true')
  expect(html.getAttribute('aria-checked')).toBe('false')
  fireEvent.click(cards)
  expect(updateSettings).toHaveBeenLastCalledWith({ nativeChatOpenUi: false })
  fireEvent.click(html)
  expect(updateSettings).toHaveBeenLastCalledWith({ nativeChatInlineVisuals: true })
})

it.each(['en', 'zh'] as const)('finds the independent row in %s', async (language) => {
  await setRendererUiLanguage(language)
  const entry = getChatOpenUiSearchEntry()
  expect(entry.targetSectionId).toBe('chat-openui')
  expect(entry.title).toBe(language === 'zh' ? 'OpenUI 交互卡片' : 'OpenUI cards')
  for (const term of ['Open UI', 'KPI', 'form', '表单', '可视化']) {
    expect(matchesSettingsSearch(term, [entry])).toBe(true)
  }
  state.settingsSearchQuery = 'unrelated filter'
  const props = { settings: getDefaultSettings('/tmp/openui-settings'), updateSettings: vi.fn() }
  const { rerender } = render(<NativeChatOpenUiSetting {...props} />)
  expect(screen.queryByRole('switch')).toBeNull()
  rerender(<NativeChatOpenUiSetting {...props} forceVisible />)
  expect(screen.getByRole('switch').getAttribute('aria-checked')).toBe('false')
})
