// @vitest-environment happy-dom

import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it } from 'vitest'
import { useAppStore } from '@/store'
import { TooltipProvider } from '@/components/ui/tooltip'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import SidebarNav from './SidebarNav'
import { AppearanceWindowSidebarSection } from '../../settings/appearance/AppearanceWindowSidebarSection'

afterEach(() => {
  cleanup()
  useAppStore.setState(useAppStore.getInitialState(), true)
})

it('starts navigation with search and leaves chat creation to the workspace', () => {
  render(
    <TooltipProvider>
      <SidebarNav />
    </TooltipProvider>
  )
  expect(screen.getAllByRole('button')[0]).toBe(
    screen.getByRole('button', { name: 'Search and commands' })
  )
  expect(screen.queryByRole('button', { name: 'New chat' })).toBeNull()
})

it('ignores a retired activity shortcut even in a legacy profile', async () => {
  const settings = {
    ...getDefaultSettings('/home/test'),
    experimentalAppRail: false,
    showActivityButton: true,
    showTasksButton: true
  }
  useAppStore.setState({ settings, activeView: 'terminal', sidebarBody: 'workspaces' })
  render(
    <TooltipProvider>
      <SidebarNav />
    </TooltipProvider>
  )
  const more = screen.getByRole('button', { name: 'More' })
  fireEvent.keyDown(more, { key: 'Enter' })
  await screen.findByRole('menuitem', { name: 'Skills' })
  expect(screen.queryByText('Tasks')).toBeNull()
  expect(screen.queryByText('Workspace board')).toBeNull()
  expect(screen.queryByText('Activity')).toBeNull()
})

it('synchronizes customization with Appearance, preserves an active page, and restores projects independently of folds', async () => {
  const settings = {
    ...getDefaultSettings('/home/test'),
    experimentalAppRail: false,
    botsEnabled: true,
    showSkillsButton: false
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
  const automations = screen.getByRole('menuitemcheckbox', { name: 'Triggers' })
  fireEvent.click(automations)
  expect(automations.getAttribute('aria-checked')).toBe('false')
  expect(screen.queryByRole('button', { name: 'Triggers' })).toBeNull()
  expect(useAppStore.getState().activeView).toBe('automations')
  const toggle = screen.getByRole('switch', { name: 'Triggers' })
  expect(toggle.getAttribute('aria-checked')).toBe('false')
  fireEvent.click(toggle)
  expect(automations.getAttribute('aria-checked')).toBe('true')
  expect(
    screen.getByRole('menuitemcheckbox', { name: 'Projects section' }).getAttribute('aria-checked')
  ).toBe('false')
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
    showSkillsButton: false,
    experimentalAppRail: false
  })
  expect(useAppStore.getState().botSidebarView.hideProjectsSection).toBe(true)
  expect(useAppStore.getState().activeView).toBe('automations')
  fireEvent.click(screen.getByRole('menuitem', { name: 'Done' }))
  expect(screen.queryByRole('menu')).toBeNull()
})
