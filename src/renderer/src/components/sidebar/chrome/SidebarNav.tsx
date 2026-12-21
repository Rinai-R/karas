import React from 'react'
import { Search, SquarePen } from 'lucide-react'
import { createNonSecureContextUuid } from '../../../../../shared/identifiers/non-secure-context-uuid'
import { captureAgentTabLaunchContext } from '@/lib/agent-session/launch/pane/agent-tab-launch-context'
import { openAgentSettingsAction } from '../../settings/navigation/open-agent-settings'
import { toast } from 'sonner'
import { agentLaunchCheckSettingsMessage } from '@/lib/agent-session/launch/failure/agent-launch-failure'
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
import { useBotForWorkspace } from '../../bots/bot-workspace'
import { useBotNewChatLaunch } from '../../bots/use-bot-new-chat-launch'
import type { Bot } from '../../../../../shared/bot-types'
import { activateRailDestination } from '../../app-rail/app-rail-destinations'
import { returnToTerminalView } from '../../app-rail/app-rail-navigation'
import { setPanelShown, sidebarPanels, type SidebarPanelId } from '../../app-rail/sidebar-panels'
import { useSidebarPanels } from '../../app-rail/use-sidebar-panels'
import { useWorkspaceBoardOpenState } from '../workspace-board/surface/workspace-board-open-state'
import { SidebarMore, type SidebarMoreHandle } from './SidebarMore'

const AgentDashboardSidebarEntry = lazyWithRetry(
  () => import('../../dashboard/sidebar/AgentDashboardSidebarEntry')
)
const LazySidebarTaskNavButton = lazyWithRetry(
  () =>
    import('./SidebarTaskNavButton').then((module) => ({ default: module.SidebarTaskNavButton })),
  { reloadKey: 'sidebar-task-nav-button' }
)

const row =
  'flex h-[35px] w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] hover:bg-worktree-sidebar-foreground/5'

function NewChatButton({ launch }: { launch: () => void }): React.JSX.Element {
  const t = useTranslate()
  return (
    <button type="button" className={row} onClick={launch}>
      <SquarePen className="size-4 shrink-0 opacity-75" strokeWidth={1.65} />
      {t('sidebarPanels.chat', 'New chat')}
    </button>
  )
}

function BotChatButton({ bot, workspaceId }: { bot: Bot; workspaceId: string }): React.JSX.Element {
  const { startSideChat } = useBotNewChatLaunch(bot, workspaceId)
  return (
    <NewChatButton
      launch={() => {
        openTerminalView()
        startSideChat(bot.agent)
      }}
    />
  )
}

function loadNewChatCommands() {
  return Promise.all([
    import('@/lib/agent-session/launch/shortcuts/agent-tab-shortcuts'),
    import('@/lib/agent-session/launch/new-tab/launch-agent-in-new-tab')
  ])
}

function openTerminalView(): void {
  returnToTerminalView({ getState: useAppStore.getState, setState: useAppStore.setState })
}

function SidebarNewChat(): React.JSX.Element {
  const workspaceId = useAppStoreKey('activeWorktreeId')
  const hostId = useAppStoreKey('activeWorkspaceExecutionHostId')
  const bot = useBotForWorkspace(workspaceId, hostId ?? undefined)
  if (bot && workspaceId) {
    return <BotChatButton bot={bot} workspaceId={workspaceId} />
  }
  const launch = async (): Promise<void> => {
    if (!workspaceId) {
      appStoreActions.openModal('worktree-palette')
      return
    }
    const context = captureAgentTabLaunchContext(workspaceId)
    const view = useAppStore.getState().activeView
    try {
      const [{ resolveDefaultAgentForWorktreeNewTab }, { launchAgentInNewTabWithOutcome }] =
        await loadNewChatCommands()
      const agent = await resolveDefaultAgentForWorktreeNewTab(useAppStore.getState, workspaceId)
      const current = useAppStore.getState()
      if (
        current.activeView !== view ||
        current.activeWorktreeId !== workspaceId ||
        current.activeWorkspaceExecutionHostId !== hostId
      ) {
        context.focusIntent.cancel()
        return
      }
      if (!agent) {
        context.focusIntent.cancel()
        openAgentSettingsAction(undefined).onClick()
        return
      }
      openTerminalView()
      launchAgentInNewTabWithOutcome({
        ...context,
        requestId: createNonSecureContextUuid(),
        worktreeId: workspaceId,
        workspaceExecutionHostId: hostId ?? undefined,
        agent,
        requestedSurface: 'chat',
        launchSource: 'sidebar'
      })
    } catch (error) {
      context.focusIntent.cancel()
      if (!(error instanceof DOMException && error.name === 'AbortError')) {
        toast.error(agentLaunchCheckSettingsMessage())
      }
    }
  }
  return <NewChatButton launch={() => void launch()} />
}

type SidebarNavProps = {
  projectScoped?: boolean
  menuRef?: React.Ref<SidebarMoreHandle>
}

function SidebarLinks({ menuRef }: SidebarNavProps): React.JSX.Element {
  const t = useTranslate()
  const { available, shown } = useSidebarPanels()
  const activeView = useAppStoreKey('activeView')
  const boardOpen = useWorkspaceBoardOpenState()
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
    if (id === 'board') {
      sidebarPanels.board.open()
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
        if (id === 'tasks') {
          return (
            <React.Suspense
              key={id}
              fallback={
                <button type="button" className={row} onClick={() => activate('tasks')}>
                  <sidebarPanels.tasks.icon
                    className="size-4 shrink-0 opacity-75"
                    strokeWidth={1.65}
                  />
                  {sidebarPanels.tasks.label(t)}
                </button>
              }
            >
              <LazySidebarTaskNavButton />
            </React.Suspense>
          )
        }
        const { icon: Icon, label } = sidebarPanels[id]
        const active = id === 'board' ? boardOpen : activeView === id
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
                data-workspace-board-trigger={id === 'board' ? '' : undefined}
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
      {projectScoped ? null : <SidebarNewChat />}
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
