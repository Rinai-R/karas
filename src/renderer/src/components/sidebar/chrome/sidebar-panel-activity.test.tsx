// @vitest-environment happy-dom

import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it } from 'vitest'
import { useAppStore } from '@/store'
import { TooltipProvider } from '@/components/ui/tooltip'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import SidebarNav from './SidebarNav'
import { availableSidebarPanels, morePanelIds, panelShown } from '../../app-rail/sidebar-panels'
import { AppearanceWindowSidebarSection } from '../../settings/appearance/AppearanceWindowSidebarSection'

afterEach(() => {
  cleanup()
  useAppStore.setState(useAppStore.getInitialState(), true)
})

it('ignores a retired activity shortcut even in a legacy profile', async () => {
  const settings = {
    ...getDefaultSettings('/home/test'),
    experimentalAppRail: false,
    showActivityButton: true,
    showTasksButton: false
  }
  useAppStore.setState({ settings, activeView: 'terminal', sidebarBody: 'workspaces' })
  render(
    <TooltipProvider>
      <SidebarNav />
    </TooltipProvider>
  )
  const more = screen.getByRole('button', { name: 'More' })
  fireEvent.keyDown(more, { key: 'Enter' })
  await screen.findByRole('menuitem', { name: 'Tasks' })
  expect(screen.queryByText('Activity')).toBeNull()
})

it('lists only hidden tools and falls back to every available shortcut when all are shown', () => {
  const settings = { ...getDefaultSettings('/home/test'), workspaceBoardAvailable: true }
  const available = availableSidebarPanels(settings, false, true)
  const shown = available.filter((id) => panelShown(id, settings))
  expect(shown).toEqual(['tasks', 'automations', 'projects'])
  expect(morePanelIds(available, shown)).toEqual([
    'artifacts',
    'skills',
    'plugins',
    'board',
    'mobile'
  ])
  expect(morePanelIds(available, available)).toEqual([
    'tasks',
    'automations',
    'artifacts',
    'skills',
    'plugins',
    'projects',
    'board',
    'mobile'
  ])
  expect(
    availableSidebarPanels({ ...settings, workspaceBoardAvailable: false }, true, false)
  ).toEqual(['tasks', 'automations', 'artifacts', 'skills', 'mobile'])
})

it('synchronizes customization with Appearance, preserves an active page, and restores projects independently of folds', async () => {
  const settings = {
    ...getDefaultSettings('/home/test'),
    experimentalAppRail: false,
    botsEnabled: true,
    workspaceBoardAvailable: true,
    showTasksButton: false
  }
  const folded = new Set(['one-project'])
  useAppStore.setState({
    settings,
    sidebarBody: 'workspaces',
    activeView: 'automations',
    collapsedGroups: folded,
    updateSettings: async (patch) => {
      useAppStore.setState((s) => ({ settings: { ...settings, ...s.settings, ...patch } }))
    },
    setBotSidebarView: (patch) =>
      useAppStore.setState((s) => ({ botSidebarView: { ...s.botSidebarView, ...patch } }))
  })
  render(
    <TooltipProvider>
      <SidebarNav />
      <AppearanceWindowSidebarSection
        settings={settings}
        updateSettings={useAppStore.getState().updateSettings}
      />
    </TooltipProvider>
  )
  const more = screen.getByRole('button', { name: 'More' })
  fireEvent.keyDown(more, { key: 'Enter' })
  fireEvent.click(await screen.findByRole('menuitem', { name: 'Customize sidebar…' }))
  expect(screen.queryByRole('menuitemcheckbox', { name: 'Activity' })).toBeNull()
  expect(screen.queryByRole('switch', { name: 'Activity' })).toBeNull()
  const automations = screen.getByRole('menuitemcheckbox', { name: 'Automations' })
  fireEvent.click(automations)
  expect(automations.getAttribute('aria-checked')).toBe('false')
  expect(screen.queryByRole('button', { name: 'Automations' })).toBeNull()
  expect(useAppStore.getState().activeView).toBe('automations')
  const toggle = screen.getByRole('switch', { name: 'Automations' })
  expect(toggle.getAttribute('aria-checked')).toBe('false')
  fireEvent.click(toggle)
  expect(automations.getAttribute('aria-checked')).toBe('true')
  fireEvent.click(screen.getByRole('menuitemcheckbox', { name: 'Projects section' }))
  fireEvent.click(screen.getByRole('menuitem', { name: 'Back to More' }))
  fireEvent.click(screen.getByRole('menuitem', { name: 'Show projects' }))
  expect(useAppStore.getState().botSidebarView.hideProjectsSection).toBe(false)
  expect(useAppStore.getState().collapsedGroups).toEqual(folded)
  await waitFor(() => expect(document.activeElement).toBe(more))
  fireEvent.keyDown(more, { key: 'ArrowDown' })
  fireEvent.click(await screen.findByRole('menuitem', { name: 'Customize sidebar…' }))
  fireEvent.click(screen.getByRole('menuitemcheckbox', { name: 'Skills' }))
  fireEvent.click(screen.getByRole('menuitem', { name: 'Reset defaults' }))
  expect(useAppStore.getState().settings).toMatchObject({
    showTasksButton: true,
    experimentalAppRail: false,
    workspaceBoardAvailable: true
  })
  expect(useAppStore.getState().activeView).toBe('automations')
  fireEvent.click(screen.getByRole('menuitem', { name: 'Done' }))
  expect(screen.queryByRole('menu')).toBeNull()
})
