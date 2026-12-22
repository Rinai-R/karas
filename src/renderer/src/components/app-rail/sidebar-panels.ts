import {
  Clock3,
  FolderGit2,
  Package,
  Puzzle,
  Smartphone,
  Sparkles,
  type LucideIcon
} from 'lucide-react'
import type { Translate } from '@/i18n/use-translate'
import type { AppState } from '@/store/types'
import type { GlobalSettings } from '../../../../shared/settings/global-settings-types'
import {
  SIDEBAR_BUTTON_DEFAULTS,
  sidebarButtonShown,
  type SidebarButtonKey
} from '../../../../shared/settings/sidebar-panels'
import type { AppRailDestinationId } from './app-rail-layout'

type PanelView = {
  group: 'tools' | 'workspace'
  icon: LucideIcon
  label: (t: Translate) => string
}

type PanelLink = PanelView & {
  kind: 'link'
  setting: SidebarButtonKey
  open: (state: AppState) => void
}

// Object keys make duplicate IDs a compile error. Declaration order is shared by all three surfaces.
export const sidebarPanels = {
  automations: {
    kind: 'link',
    group: 'tools',
    icon: Clock3,
    label: (t) => t('auto.components.sidebar.SidebarNav.f323383e9a', 'Triggers'),
    setting: 'showAutomationsButton',
    open: (s) => {
      s.openAutomationsPage()
      s.recordAutomationsPageVisit({ page: 'triggers' })
      s.setAutomationsPageLocationRequest({ page: 'triggers' })
    }
  },
  artifacts: {
    kind: 'link',
    group: 'tools',
    icon: Package,
    label: (t) => t('auto.components.sidebar.SidebarNav.artifacts', 'Artifacts'),
    setting: 'showArtifactsButton',
    open: (s) => s.openArtifactsPage()
  },
  skills: {
    kind: 'link',
    group: 'tools',
    icon: Sparkles,
    label: (t) => t('auto.components.sidebar.SidebarNav.skills', 'Skills'),
    setting: 'showSkillsButton',
    open: (s) => s.openSkillsPage()
  },
  plugins: {
    kind: 'link',
    group: 'tools',
    icon: Puzzle,
    label: (t) => t('auto.components.settings.PluginsSettingsSection.title', 'Plugins'),
    setting: 'showPluginsButton',
    open: (s) => s.openPluginsPage()
  },
  projects: {
    kind: 'section',
    group: 'workspace',
    icon: FolderGit2,
    label: (t) => t('sidebarPanels.projects', 'Projects section')
  },
  mobile: {
    kind: 'link',
    group: 'workspace',
    icon: Smartphone,
    label: (t) => t('sidebarPanels.mobile', 'Mobile connection'),
    setting: 'showMobileButton',
    open: (s) => s.openMobilePage()
  }
} satisfies Record<AppRailDestinationId, PanelLink> & {
  projects: PanelView & { kind: 'section' }
}

export type SidebarPanelId = keyof typeof sidebarPanels
export const sidebarPanelIds = Object.keys(sidebarPanels).filter((id): id is SidebarPanelId =>
  Object.hasOwn(sidebarPanels, id)
)

export function availableSidebarPanels(web: boolean, projectsAllowed: boolean) {
  return sidebarPanelIds.filter((id) => {
    switch (id) {
      case 'plugins':
        return !web
      case 'projects':
        return projectsAllowed
      case 'automations':
      case 'artifacts':
      case 'skills':
      case 'mobile':
        return true
    }
  })
}

export function panelShown(
  id: SidebarPanelId,
  settings: Partial<GlobalSettings> | null | undefined,
  projectsHidden = true
): boolean {
  const panel = sidebarPanels[id]
  return panel.kind === 'section' ? !projectsHidden : sidebarButtonShown(settings, panel.setting)
}

export function morePanelIds(available: SidebarPanelId[], shown: SidebarPanelId[]) {
  const hidden = available.filter((id) => !shown.includes(id))
  return hidden.length ? hidden : available
}

export function setPanelShown(state: AppState, id: SidebarPanelId, shown: boolean): void {
  const panel = sidebarPanels[id]
  if (panel.kind === 'section') {
    state.setBotSidebarView({ hideProjectsSection: !shown })
  } else {
    void state.updateSettings({ [panel.setting]: shown })
  }
}

export function resetSidebarPanels(state: AppState, available: SidebarPanelId[]): void {
  const patch: Partial<GlobalSettings> = {}
  for (const id of available) {
    const panel = sidebarPanels[id]
    if (panel.kind === 'section') {
      if (!state.botSidebarView.hideProjectsSection) {
        state.setBotSidebarView({ hideProjectsSection: true })
      }
    } else {
      patch[panel.setting] = SIDEBAR_BUTTON_DEFAULTS[panel.setting]
    }
  }
  void state.updateSettings(patch)
}
