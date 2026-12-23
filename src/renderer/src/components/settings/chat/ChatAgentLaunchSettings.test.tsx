// @vitest-environment happy-dom

import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import { TooltipProvider } from '@/components/ui/tooltip'
import { getAgentCatalog } from '@/lib/agent-catalog/agent-catalog'
import { ChatAgentLaunchSettings } from './ChatAgentLaunchSettings'

const { mockState, chatHost } = vi.hoisted(() => {
  const detected: { host: string[] | null } = { host: null }
  const settings: Partial<GlobalSettings> | null = null
  return {
    mockState: {
      settingsSearchQuery: '',
      settings,
      localDetectedAgentIdsByContext: detected,
      ensureNativeDetectedAgents: async () => []
    },
    chatHost: { agents: ['claude', 'codex'], chatOnly: '' }
  }
})

vi.mock('@/store/index', async () => ({
  useAppStore: (await import('zustand')).create(() => mockState)
}))
vi.mock('@/store/use-app-store-keys', () => ({
  useAppStoreKey: () => mockState.settingsSearchQuery
}))
vi.mock('@/store/slices/runtime-status/views/use-runtime-status-view', () => ({
  useAppStoreWithHostStatuses: () => chatHost.chatOnly
}))
vi.mock('@/lib/agent-session/launch/inventory/host-chat-program-acquisition', () => ({
  useChatProgramFacts: () => {}
}))
vi.mock('@/runtime/native-chat/agent-catalogs/chat-provider-agents', () => ({
  chatProviderAgents: () => chatHost.agents,
  managedRuntimeChatAgents: () => new Set<string>(),
  useHostStructuredAgentsVersion: () => 0
}))

beforeEach(() => {
  mockState.settingsSearchQuery = ''
  mockState.localDetectedAgentIdsByContext.host = ['claude', 'codex', 'aider']
  chatHost.chatOnly = ''
})
afterEach(cleanup)

const settings: GlobalSettings = {
  ...getDefaultSettings('/tmp/fixture-home'),
  agentDefaultSurface: 'chat'
}

function show(overrides: Partial<GlobalSettings> = {}) {
  const updateSettings = vi.fn()
  render(
    <TooltipProvider>
      <ChatAgentLaunchSettings
        settings={{ ...settings, ...overrides }}
        updateSettings={updateSettings}
      />
    </TooltipProvider>
  )
  return updateSettings
}

const label = (id: string) => getAgentCatalog().find((agent) => agent.id === id)!.label
const choice = (id: string, name: 'Chat' | 'CLI') =>
  screen
    .getByRole('radiogroup', { name: `Open ${label(id)} as` })
    .querySelector(`[role="radio"]:nth-child(${name === 'Chat' ? 1 : 2})`)!

it('follows the default until overridden, and drops the override when the default is picked', async () => {
  const updateSettings = show({ nativeChatProviders: { codex: false } })
  expect(choice('claude', 'Chat').getAttribute('aria-checked')).toBe('true')
  expect(choice('codex', 'CLI').getAttribute('aria-checked')).toBe('true')

  fireEvent.click(choice('codex', 'Chat'))
  await waitFor(() => expect(updateSettings).toHaveBeenCalledWith({ nativeChatProviders: {} }))
})

it('says why an agent opens only one way instead of drawing a dead choice', () => {
  mockState.localDetectedAgentIdsByContext.host = ['aider']
  chatHost.chatOnly = 'claude'
  show()
  expect(screen.queryByRole('radiogroup')).toBeNull()
  expect(
    screen.getByText(`${label('aider')} has no chat in Karas, so it opens in its CLI.`)
  ).toBeTruthy()
  expect(
    screen.getByText(`Install the ${label('claude')} CLI to open it in a terminal.`)
  ).toBeTruthy()
})

it('counts no agent as uninstalled while detection is pending', () => {
  mockState.localDetectedAgentIdsByContext.host = null
  show()
  expect(screen.getByRole('status').textContent).toBe('Detecting installed agents…')
  expect(screen.queryByRole('button', { name: /uninstalled/ })).toBeNull()
})

it('keeps uninstalled agents behind one row, and finds one by name in search', () => {
  show()
  expect(screen.queryByText(label('gemini'))).toBeNull()
  const enabled = getAgentCatalog().length - (settings.disabledTuiAgents?.length ?? 0)
  fireEvent.click(screen.getByRole('button', { name: `Show ${enabled - 3} uninstalled agents` }))
  expect(screen.getByRole('link', { name: `Install ${label('gemini')}` })).toBeTruthy()

  cleanup()
  mockState.settingsSearchQuery = label('gemini')
  show()
  expect(screen.getByRole('link', { name: `Install ${label('gemini')}` })).toBeTruthy()
  expect(screen.queryByText(label('claude'))).toBeNull()
})
