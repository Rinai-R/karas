/** Navigation only. Existing inbox and board capabilities remain independent. */
export type SidebarNavigationSettings = {
  showActivityButton?: boolean
  showWorkspaceBoardButton?: boolean
}

// Project visibility lives in botSidebarView, independently of the project fold.
export const SIDEBAR_BUTTON_DEFAULTS = {
  showTasksButton: true,
  showAutomationsButton: true,
  showArtifactsButton: false,
  showSkillsButton: false,
  showPluginsButton: false,
  showActivityButton: false,
  showWorkspaceBoardButton: false,
  showMobileButton: false
}

export type SidebarButtonKey = keyof typeof SIDEBAR_BUTTON_DEFAULTS

export function sidebarButtonShown(
  settings: Partial<Record<SidebarButtonKey, boolean>> | null | undefined,
  key: SidebarButtonKey
): boolean {
  const value = settings?.[key]
  return typeof value === 'boolean' ? value : SIDEBAR_BUTTON_DEFAULTS[key]
}

const buttonKeys = Object.keys(SIDEBAR_BUTTON_DEFAULTS).filter((key): key is SidebarButtonKey =>
  Object.hasOwn(SIDEBAR_BUTTON_DEFAULTS, key)
)

export function normalizeSidebarButtons(
  settings: Partial<Record<SidebarButtonKey, boolean>> | undefined
) {
  const buttons: Record<SidebarButtonKey, boolean> = { ...SIDEBAR_BUTTON_DEFAULTS }
  for (const key of buttonKeys) {
    buttons[key] = sidebarButtonShown(settings, key)
  }
  return buttons
}
