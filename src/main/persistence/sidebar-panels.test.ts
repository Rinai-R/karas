import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DEFAULT_BOT_SIDEBAR_VIEW } from '../../shared/bots/bot-sidebar-view'
import { closeTestStores, createStore, testState, writeDataFile } from './persistence-test-harness'

vi.mock('electron', () => ({
  app: { getPath: () => testState.dir },
  safeStorage: { isEncryptionAvailable: () => false }
}))

beforeEach(() => {
  testState.dir = mkdtempSync(join(tmpdir(), 'karas-sidebar-panels-'))
})

afterEach(async () => {
  await closeTestStores()
  rmSync(testState.dir, { recursive: true, force: true })
})

it('applies the new terminal surface only to new profiles and preserves explicit overrides', async () => {
  const store = createStore()
  expect(store.getSettings()).toMatchObject({
    terminalThemeLight: 'Glacier Slate',
    terminalThemeDark: 'Obsidian Frost',
    terminalLineHeight: 1.4,
    terminalBackgroundOpacity: 0.92,
    terminalFontFamily:
      process.platform === 'win32'
        ? 'Cascadia Mono'
        : process.platform === 'linux'
          ? 'DejaVu Sans Mono'
          : 'SF Mono',
    windowMaterial: 'blur',
    windowChromeOpacity: 0.7
  })
  const custom = {
    terminalFontFamily: 'Menlo',
    terminalFontSize: 16,
    terminalLineHeight: 1.15,
    terminalThemeDark: 'Dracula',
    terminalThemeLight: 'Builtin Tango Light',
    terminalBackgroundOpacity: 1,
    windowMaterial: 'off',
    windowChromeOpacity: 1,
    windowChromeTranslucent: false
  } as const
  store.updateSettings(custom)
  await store.flushAsync()
  await closeTestStores()
  expect(createStore().getSettings()).toMatchObject(custom)
})

it.each([
  [0.92, undefined, 0.7],
  [0.92, 0.98, 0.98],
  [0.55, undefined, undefined],
  [1, undefined, undefined]
] as const)('loads blurred canvas %s with saved sidebar %s', (canvas, chrome, expected) => {
  writeDataFile({
    schemaVersion: 1,
    repos: [],
    worktreeMeta: {},
    settings: {
      windowMaterial: 'blur',
      terminalBackgroundOpacity: canvas,
      windowChromeOpacity: chrome
    },
    ui: {},
    githubCache: { pr: {}, issue: {} },
    workspaceSession: {}
  })
  expect(createStore().getSettings().windowChromeOpacity).toBe(expected)
})

it('keeps legacy panel choices, project visibility and independent folds across restart', async () => {
  writeDataFile({
    schemaVersion: 1,
    repos: [],
    worktreeMeta: {},
    settings: {
      showTasksButton: false,
      showSkillsButton: true,
      showActivityButton: true,
      showWorkspaceBoardButton: 1
    },
    ui: { sidebarBody: 'agents' },
    githubCache: { pr: {}, issue: {} },
    workspaceSession: {}
  })
  const store = createStore()
  expect(store.getSettings()).not.toHaveProperty('showActivityButton')
  expect(store.getSettings()).toMatchObject({
    showTasksButton: false,
    showSkillsButton: true,
    showAutomationsButton: true,
    showWorkspaceBoardButton: false,
    showMobileButton: true
  })
  store.updateSettings({ showWorkspaceBoardButton: true })
  store.updateUI({
    botSidebarView: { ...DEFAULT_BOT_SIDEBAR_VIEW, hideProjectsSection: true },
    collapsedGroups: ['projects']
  })
  await store.flushAsync()
  await closeTestStores()
  const reopened = createStore()
  expect(reopened.getSettings()).toMatchObject({
    showWorkspaceBoardButton: true,
    showTasksButton: false,
    showSkillsButton: true
  })
  expect(reopened.getUI()).toMatchObject({
    botSidebarView: { hideProjectsSection: true },
    collapsedGroups: ['projects']
  })
})
