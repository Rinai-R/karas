import { afterEach, expect, it } from 'vitest'
import { useAppStore } from '@/store/index'
import { activateWorkspacesRailItem } from './app-rail-navigation'
import { makePersistedUI } from '@/store/slices/ui/ui-slice-test-harness'

const initial = useAppStore.getState()

afterEach(() => {
  useAppStore.setState(initial, true)
})

it('returns to workspaces when a legacy profile requested the retired agents list', () => {
  const store = useAppStore.getState()
  useAppStore.setState({ sidebarBody: 'agents' })
  const legacy = { ...makePersistedUI({}), sidebarBody: 'agents' }
  store.hydratePersistedUI(legacy)
  store.openAutomationsPage()
  store.setSidebarOpen(false)
  activateWorkspacesRailItem(useAppStore)
  expect(useAppStore.getState()).toMatchObject({
    sidebarBody: 'workspaces',
    activeView: 'terminal',
    sidebarOpen: true
  })
})
