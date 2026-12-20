import React from 'react'
import { EyeOff, Github, Gitlab } from 'lucide-react'
import { sidebarPanels } from '../../app-rail/sidebar-panels'
import { JiraIcon } from '@/components/icons/JiraIcon'
import { LinearIcon } from '@/components/icons/LinearIcon'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger
} from '@/components/ui/context-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { PER_REPO_FETCH_LIMIT } from '../../../../../shared/work-items/work-item-pagination'
import { getLocalPreflightContext } from '@/runtime/hosts/preflight/local-preflight-context'
import { cn } from '@/lib/class-names'
import { useAppStore } from '@/store/index'
import { useAppStoreFields, useAppStoreKey } from '@/store/use-app-store-keys'
import { useRepoMap } from '@/store/repos/use-repository-catalog'
import { useTranslate } from '@/i18n/use-translate'
import { isGitRepoKind } from '../../../../../shared/repository/repo-kind'
import { getGitHubLandingQuery } from '../../../../../shared/work-items/task-github-search'
import {
  normalizeVisibleTaskProviders,
  restoreAvailableDefaultTaskProvider,
  resolveVisibleTaskProvider
} from '../../../../../shared/work-items/task-providers'
import { localPreflightContextKey } from '../../../runtime/hosts/preflight/local-preflight-context-key'
import { appStoreActions } from '@/store/actions'

function HideTaskSidebarMenu({ onHide }: { onHide: () => void }): React.JSX.Element {
  const t = useTranslate()
  return (
    <ContextMenuContent>
      <ContextMenuItem onSelect={onHide}>
        <EyeOff className="size-3.5" />
        {t('auto.components.sidebar.SidebarNav.d599269755', 'Hide from sidebar')}
      </ContextMenuItem>
    </ContextMenuContent>
  )
}

function TaskProviderShortcut({
  label,
  onOpen,
  children
}: {
  label: string
  onOpen: () => void
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          onClick={onOpen}
          className="rounded p-0.5 text-muted-foreground/70 transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-worktree-sidebar-ring"
          aria-label={label}
        >
          {children}
        </button>
      </TooltipTrigger>
      <TooltipContent side="top" sideOffset={4}>
        {label}
      </TooltipContent>
    </Tooltip>
  )
}

export function SidebarTaskNavButton(): React.JSX.Element | null {
  const t = useTranslate()
  const openTaskPage = appStoreActions.openTaskPage
  const updateSettings = appStoreActions.updateSettings
  const activeView = useAppStoreKey('activeView')
  const repos = useAppStoreKey('repos')
  const repoMap = useRepoMap()
  const rawVisibleTaskProviders = useAppStoreKey(
    'settings',
    (settings) => settings?.visibleTaskProviders
  )
  const defaultTaskSource = useAppStoreKey(
    'settings',
    (settings) => settings?.defaultTaskSource ?? 'github'
  )
  const preflightStatus = useAppStoreKey('preflightStatus')
  const preflightStatusChecked = useAppStoreKey('preflightStatusChecked')
  const preflightStatusContextKey = useAppStoreKey('preflightStatusContextKey')
  const refreshPreflightStatus = appStoreActions.refreshPreflightStatus
  const expectedPreflightContextKey = useAppStore((s) =>
    localPreflightContextKey(getLocalPreflightContext(s))
  )
  const linearStatus = useAppStoreKey('linearStatus')
  const linearStatusChecked = useAppStoreKey('linearStatusChecked')
  const checkLinearConnection = appStoreActions.checkLinearConnection
  const prefetchWorkItems = appStoreActions.prefetchWorkItems
  const activeRepoId = useAppStoreKey('activeRepoId')
  const landingTaskQuery = useAppStoreFields(['taskResumeState', 'settings'], (s) =>
    getGitHubLandingQuery(s.taskResumeState, s.settings?.defaultTaskViewPreset)
  )
  const preferredVisibleTaskProviders = React.useMemo(
    () => normalizeVisibleTaskProviders(rawVisibleTaskProviders),
    [rawVisibleTaskProviders]
  )
  const preflightStatusCurrent = preflightStatusContextKey === expectedPreflightContextKey
  const visibleTaskProviders = React.useMemo(
    () =>
      restoreAvailableDefaultTaskProvider(
        preferredVisibleTaskProviders,
        {
          gitlabInstalled: preflightStatusCurrent && preflightStatus?.glab?.installed === true,
          linearConnected: linearStatus.connected === true
        },
        defaultTaskSource
      ),
    [
      defaultTaskSource,
      linearStatus.connected,
      preferredVisibleTaskProviders,
      preflightStatusCurrent,
      preflightStatus?.glab?.installed
    ]
  )
  const resolvedDefaultTaskSource = React.useMemo(
    () => resolveVisibleTaskProvider(defaultTaskSource, visibleTaskProviders),
    [defaultTaskSource, visibleTaskProviders]
  )

  React.useEffect(() => {
    if (!preflightStatusChecked || !preflightStatusCurrent) {
      void refreshPreflightStatus()
    }
    if (!linearStatusChecked) {
      void checkLinearConnection()
    }
  }, [
    checkLinearConnection,
    linearStatusChecked,
    preflightStatusChecked,
    preflightStatusCurrent,
    refreshPreflightStatus
  ])

  const handlePrefetch = React.useCallback(() => {
    if (resolvedDefaultTaskSource !== 'github') {
      return
    }
    const activeRepo = activeRepoId ? (repoMap.get(activeRepoId) ?? null) : null
    const activeGitRepo = activeRepo && isGitRepoKind(activeRepo) ? activeRepo : null
    const firstGitRepo = activeGitRepo ?? repos.find((r) => isGitRepoKind(r))
    if (firstGitRepo?.path) {
      prefetchWorkItems(firstGitRepo.id, firstGitRepo.path, PER_REPO_FETCH_LIMIT, landingTaskQuery)
    }
  }, [activeRepoId, landingTaskQuery, prefetchWorkItems, repoMap, repos, resolvedDefaultTaskSource])

  const hideTasksButton = React.useCallback(() => {
    void updateSettings({ showTasksButton: false })
  }, [updateSettings])

  const TaskIcon = sidebarPanels.tasks.icon

  const tasksActive = activeView === 'tasks'

  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        {/* Why: shortcuts sit beside the Tasks button, not inside it, so each stays keyboard-reachable. */}
        <div className="group relative">
          <button
            type="button"
            onClick={() => openTaskPage()}
            onPointerEnter={handlePrefetch}
            onFocus={handlePrefetch}
            aria-current={tasksActive ? 'page' : undefined}
            data-contextual-tour-target="sidebar-tasks"
            className={cn(
              'flex h-[35px] w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px]',
              tasksActive
                ? 'bg-worktree-sidebar-accent text-worktree-sidebar-accent-foreground'
                : 'group-hover:bg-worktree-sidebar-foreground/5'
            )}
          >
            <TaskIcon className="size-4 shrink-0 opacity-75" strokeWidth={1.65} />
            <span className="flex-1">{sidebarPanels.tasks.label(t)}</span>
          </button>
          <span className="absolute right-2 top-1/2 flex -translate-y-1/2 items-center gap-1 can-hover:pointer-events-none can-hover:opacity-0 can-hover:group-hover:pointer-events-auto can-hover:group-hover:opacity-100 can-hover:group-focus-within:pointer-events-auto can-hover:group-focus-within:opacity-100">
            {visibleTaskProviders.includes('github') ? (
              <TaskProviderShortcut
                label={t('auto.components.sidebar.SidebarNav.0ccba862b8', 'Open GitHub tasks')}
                onOpen={() => openTaskPage({ taskSource: 'github' })}
              >
                <Github className="size-3.5" aria-hidden />
              </TaskProviderShortcut>
            ) : null}
            {visibleTaskProviders.includes('gitlab') ? (
              <TaskProviderShortcut
                label={t('auto.components.sidebar.SidebarNav.196c1b5362', 'Open GitLab tasks')}
                onOpen={() => openTaskPage({ taskSource: 'gitlab' })}
              >
                <Gitlab className="size-3.5" aria-hidden />
              </TaskProviderShortcut>
            ) : null}
            {visibleTaskProviders.includes('linear') ? (
              <TaskProviderShortcut
                label={t('auto.components.sidebar.SidebarNav.c39ab10000', 'Open Linear tasks')}
                onOpen={() => openTaskPage({ taskSource: 'linear' })}
              >
                <LinearIcon className="size-3.5" />
              </TaskProviderShortcut>
            ) : null}
            {visibleTaskProviders.includes('jira') ? (
              <TaskProviderShortcut
                label={t('auto.components.sidebar.SidebarNav.e7ad3c540d', 'Open Jira tasks')}
                onOpen={() => openTaskPage({ taskSource: 'jira' })}
              >
                <JiraIcon className="size-3.5" />
              </TaskProviderShortcut>
            ) : null}
          </span>
        </div>
      </ContextMenuTrigger>
      <HideTaskSidebarMenu onHide={hideTasksButton} />
    </ContextMenu>
  )
}
