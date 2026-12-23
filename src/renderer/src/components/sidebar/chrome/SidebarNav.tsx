import React from 'react'
import { Search } from 'lucide-react'
import { useAppStore } from '@/store/index'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { cn } from '@/lib/class-names'
import { useOptionalShortcutLabel } from '@/lib/keyboard/useShortcutLabel'
import { useMobileSidebarOnboardingBadge } from './mobile-sidebar-onboarding-badge'
import { ContextMenu, ContextMenuTrigger } from '@/components/ui/context-menu'
import { SetupGuideSidebarEntry } from '../../setup-guide/SetupGuideSidebarEntry'
import { HideSidebarMenu } from './sidebar-nav-controls'
import { WorktreeJumpPalette } from '@/components/worktree-jump/worktree-jump-palette-preload'
import { useTranslate } from '@/i18n/use-translate'
import { lazyWithRetry } from '@/app-shell/startup/lazy-with-retry'
import { useCurrentWindowProjectClaim } from '@/lib/workspace/ownership/window-ownership-client'
import { findProjectWindowRepo } from '@/lib/workspace/creation/project-window-create-target'
import { appStoreActions } from '@/store/actions'
import { activateRailDestination } from '../../app-rail/app-rail-destinations'
import { setPanelShown, sidebarPanels, type SidebarPanelId } from '../../app-rail/sidebar-panels'
import { useSidebarPanels } from '../../app-rail/use-sidebar-panels'
import { SidebarMore, type SidebarMoreHandle } from './SidebarMore'

const AgentDashboardSidebarEntry = lazyWithRetry(
  () => import('../../dashboard/sidebar/AgentDashboardSidebarEntry')
)

const row =
  'flex h-[35px] w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] hover:bg-worktree-sidebar-foreground/5'

type SidebarNavProps = {
  projectScoped?: boolean
  menuRef?: React.Ref<SidebarMoreHandle>
}

function SidebarLinks({ menuRef }: SidebarNavProps): React.JSX.Element {
  const t = useTranslate()
  const { available, shown } = useSidebarPanels()
  const activeView = useAppStoreKey('activeView')
  const dashboard = useAppStoreKey('settings', (s) => s?.experimentalAgentDashboardPopout === true)
  const mobileBadge = useMobileSidebarOnboardingBadge(shown.includes('mobile'))
  const activate = (id: SidebarPanelId): void => {
    const state = useAppStore.getState()
    if (id === 'projects') {
      if (state.botSidebarView.hideProjectsSection) {
        setPanelShown(state, id, true)
      } else {
        requestAnimationFrame(() =>
          document
            .querySelector<HTMLElement>(
              '[data-sidebar-section-fold="projects"], [data-sidebar-section-fold="workspaces"]'
            )
            ?.focus()
        )
      }
      return
    }
    if (id === 'mobile') {
      mobileBadge.dismiss()
    }
    activateRailDestination(id)
  }
  return (
    <>
      {shown.map((id) => {
        if (id === 'projects') {
          return null
        }
        const { icon: Icon, label } = sidebarPanels[id]
        const active = activeView === id
        return (
          <ContextMenu key={id}>
            <ContextMenuTrigger asChild>
              <button
                type="button"
                className={cn(
                  row,
                  active && 'bg-worktree-sidebar-accent text-worktree-sidebar-accent-foreground'
                )}
                onClick={() => activate(id)}
                aria-label={label(t)}
                aria-current={active ? 'page' : undefined}
              >
                <Icon className="size-4 shrink-0 opacity-75" strokeWidth={1.65} />
                <span className="truncate">{label(t)}</span>
                {id === 'mobile' && mobileBadge.visible ? (
                  <span className="ml-auto rounded-full bg-sidebar-accent px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                    {t('auto.components.sidebar.SidebarNav.c86d83b5c3', 'New')}
                  </span>
                ) : null}
              </button>
            </ContextMenuTrigger>
            <HideSidebarMenu onHide={() => setPanelShown(useAppStore.getState(), id, false)} />
          </ContextMenu>
        )
      })}
      <SidebarMore menuRef={menuRef} available={available} shown={shown} onActivate={activate} />
      <SetupGuideSidebarEntry />
      {dashboard ? (
        <React.Suspense fallback={null}>
          <AgentDashboardSidebarEntry />
        </React.Suspense>
      ) : null}
    </>
  )
}

const SidebarNav = React.memo(function SidebarNav({
  projectScoped = false,
  ...props
}: SidebarNavProps) {
  const t = useTranslate()
  const projectClaim = useCurrentWindowProjectClaim()
  const repos = useAppStoreKey('repos')
  const projectName =
    projectScoped && projectClaim
      ? (findProjectWindowRepo(repos, projectClaim)?.displayName ?? projectClaim.repoId)
      : null
  const shortcut = useOptionalShortcutLabel('worktree.palette')
  const search = projectName
    ? t('sidebar.projectWindow.searchProject', 'Search {{project}}', { project: projectName })
    : t('sidebarPanels.search', 'Search and commands')
  return (
    <div
      className="flex shrink-0 flex-col px-4 pt-1 pb-2 text-worktree-sidebar-foreground"
      data-contextual-tour-target="sidebar-navigation"
    >
      <button
        type="button"
        aria-label={search}
        onClick={() => appStoreActions.openModal('worktree-palette')}
        onPointerEnter={WorktreeJumpPalette.preload}
        onFocus={WorktreeJumpPalette.preload}
        className={row}
      >
        <Search className="size-4 shrink-0 opacity-75" strokeWidth={1.65} />
        <span className="truncate">{search}</span>
        <span aria-hidden className="ml-auto text-[11px] opacity-55">
          {shortcut}
        </span>
      </button>
      {projectScoped ? null : <SidebarLinks {...props} />}
    </div>
  )
})

export default SidebarNav
