// @vitest-environment happy-dom

import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { setRendererUiLanguage } from '@/i18n/i18n'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import { ChatVisualSettings } from './ChatVisualSettings'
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
  const rows = (openUi: boolean | undefined, html: boolean) => (
    <ChatVisualSettings
      settings={{ ...settings, nativeChatOpenUi: openUi, nativeChatInlineVisuals: html }}
      updateSettings={updateSettings}
    />
  )
  const { rerender } = render(rows(undefined, true))
  const cards = screen.getByRole('switch', { name: 'OpenUI interactive cards' })
  const html = screen.getByRole('switch', { name: 'Inline HTML visuals' })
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
  for (const term of ['Open UI', 'KPI', 'form', '表单', '可视化']) {
    expect(matchesSettingsSearch(term, [entry])).toBe(true)
  }
  state.settingsSearchQuery = 'unrelated filter'
  const props = { settings: getDefaultSettings('/tmp/openui-settings'), updateSettings: vi.fn() }
  const { rerender } = render(<ChatVisualSettings {...props} />)
  expect(screen.queryByRole('switch')).toBeNull()
  rerender(<ChatVisualSettings {...props} forceVisible />)
  expect(screen.getAllByRole('switch').map((row) => row.getAttribute('aria-checked'))).toEqual([
    'true',
    'false'
  ])
})
