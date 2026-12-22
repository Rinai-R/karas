import React from 'react'
import { cn } from '@/lib/class-names'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { isProjectWindow, isTabWindow } from '@/lib/workspace/ownership/window-ownership-client'
import type { VirtualizedScrollAnchor } from '@/lib/list-interaction/virtualized-scrolling/useVirtualizedScrollAnchor'
import { PROJECTS_SECTION_GROUP_KEY } from '../../../../../shared/sidebar-list/sections/group-keys'
import SidebarHeader from './SidebarHeader'
import WorktreeList from '../worktree-list/listing/WorktreeList'
import { SidebarProjectsListSlot } from '../SidebarBotsSplit'

/** Scoped sidebar body for popped-out project, workspace, and tab windows. */
export function ScopedWindowSidebarList({
  projectRepoId,
  worktreeScrollOffsetRef,
  worktreeScrollAnchorRef,
  projectsCollapseTarget,
  onProjectsCollapseTargetChange
}: {
  projectRepoId?: string
  worktreeScrollOffsetRef: React.RefObject<number>
  worktreeScrollAnchorRef: React.RefObject<VirtualizedScrollAnchor>
  projectsCollapseTarget: HTMLDivElement | null
  onProjectsCollapseTargetChange: React.Ref<HTMLDivElement>
}): React.JSX.Element {
  const showSectionBar = !isTabWindow()
  const projectScoped = isProjectWindow()
  const projectsCollapsed = useAppStoreKey(
    'collapsedGroups',
    (collapsedGroups) => showSectionBar && collapsedGroups.has(PROJECTS_SECTION_GROUP_KEY)
  )

  return (
    <div
      data-scoped-window-sidebar=""
      data-project-window-repo-id={projectRepoId}
      className={cn('flex min-h-0 flex-1 flex-col', !showSectionBar && 'pt-1')}
    >
      {showSectionBar ? (
        <SidebarHeader
          flushTop
          collapsible
          reorderable={false}
          windowScoped
          projectScoped={projectScoped}
          projectsCollapseTarget={onProjectsCollapseTargetChange}
        />
      ) : null}
      <SidebarProjectsListSlot botsShown={false} collapsed={projectsCollapsed}>
        <WorktreeList
          scrollOffsetRef={worktreeScrollOffsetRef}
          scrollAnchorRef={worktreeScrollAnchorRef}
          projectsCollapseTarget={projectsCollapseTarget}
        />
      </SidebarProjectsListSlot>
    </div>
  )
}
