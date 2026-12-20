import React from 'react'
import { Kanban } from 'lucide-react'
import { useUiLanguageRevision } from '@/i18n/use-ui-language-revision'
import { Button } from '@/components/ui/button'
import { Tooltip, TooltipTrigger, TooltipContent } from '@/components/ui/tooltip'
import { ScrollToCurrentWorkspaceToolbarButton } from '../worktree-list/navigation/ScrollToCurrentWorkspaceToolbarButton'
import { createPortal } from 'react-dom'
import { SidebarSettingsHelpMenu, useSetupMilestones } from './SidebarSettingsHelpMenu'
import { useHelpMenuController } from './help-menu-controller'
import { AppRailAccountMenu } from '../../app-rail/AppRailAccountMenu'
import { getTranslatedExecutionHostLabel } from '@/runtime/hosts/display/execution-host-label'
import { getHostSettingOverride } from '../../../../../shared/execution-host/host-setting-overrides'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../../shared/execution-host/execution-host'
import { appStoreActions } from '@/store/actions'
import { selectAppRailVisible } from '@/components/app-rail/app-rail-layout'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreFields, useAppStoreKey } from '@/store/use-app-store-keys'
import { WorkspaceBoardMovedHint } from './WorkspaceBoardMovedHint'
import { useWorkspaceBoardMovedHint } from './use-workspace-board-moved-hint'

type WorkspaceBoardButtonProps = {
  workspaceBoardOpen: boolean
  workspaceBoardDragPreviewOpen?: boolean
  onWorkspaceBoardToggle: () => void
}

type SidebarToolbarProps = WorkspaceBoardButtonProps & {
  /** False for profiles first loaded after the board was retired for new users. */
  workspaceBoardAvailable?: boolean
  /** When mounted with the project section, its header owns the board and reveal controls. */
  boardTarget?: HTMLElement | null
  projectScoped?: boolean
}

const SidebarToolbar = React.memo(function SidebarToolbar({
  workspaceBoardAvailable = true,
  boardTarget,
  projectScoped = false,
  ...boardProps
}: SidebarToolbarProps) {
  // Subscribe across this memo boundary so asynchronously applied locale changes relabel the toolbar and its children.
  useUiLanguageRevision()
  const appRailVisible = useAppStoreFields(
    ['settings', 'sidebarOpen', 'activeView'],
    selectAppRailVisible
  )
  if (appRailVisible) {
    return null
  }
  const board =
    workspaceBoardAvailable && !projectScoped ? (
      <WorkspaceBoardToolbarButton {...boardProps} inHeader={Boolean(boardTarget)} />
    ) : null
  return (
    <div className="mt-auto flex shrink-0 items-center justify-between gap-1 px-4 py-2 text-worktree-sidebar-foreground">
      <SidebarDeviceMenu />
      {boardTarget === undefined ? (
        <>
          <ScrollToCurrentWorkspaceToolbarButton />
          {board}
        </>
      ) : boardTarget ? (
        createPortal(board, boardTarget)
      ) : null}
      <SidebarSettingsHelpMenu projectScoped={projectScoped} />
    </div>
  )
})

function SidebarDeviceMenu(): React.JSX.Element {
  const t = useTranslate()
  const deviceName =
    useAppStoreKey('settings', (settings) =>
      getHostSettingOverride(settings, LOCAL_EXECUTION_HOST_ID, 'displayLabel')
    ) || getTranslatedExecutionHostLabel(LOCAL_EXECUTION_HOST_ID, t)
  const milestones = useSetupMilestones()
  const help = useHelpMenuController(null, 'grouped')
  return (
    <>
      <AppRailAccountMenu
        deviceName={deviceName}
        help={help}
        milestones={milestones}
        settingsActive={false}
        onOpenSettings={appStoreActions.openSettingsPage}
        tabStop
      />
      {help.dialog}
    </>
  )
}

function WorkspaceBoardToolbarButton({
  inHeader,
  workspaceBoardOpen,
  workspaceBoardDragPreviewOpen = false,
  onWorkspaceBoardToggle
}: WorkspaceBoardButtonProps & { inHeader: boolean }): React.JSX.Element {
  const t = useTranslate()
  const movedHint = useWorkspaceBoardMovedHint()
  const movedHintId = React.useId()
  const boardButtonRef = React.useRef<HTMLButtonElement>(null)
  // Never forced open. While the moved hint shows or fades, the label's content is unmounted outright (an
  // exiting label would keep its Escape layer) and any open intent is dropped, so two bubbles never stack.
  const [boardLabelOpen, setBoardLabelOpen] = React.useState(false)
  const boardLabelSuppressed = movedHint.labelSuppressed
  // Each suppression bumps this; a hover or focus begun before the latest one can't open the label later
  // (Radix may still hold a delayed open armed before the hint appeared). Only a gesture that starts after
  // suppression ends records the new value; one made during it (e.g. Tab in the fade) validates nothing.
  const labelSuppressionCountRef = React.useRef(0)
  const labelGestureCountRef = React.useRef(0)
  React.useEffect(() => {
    if (boardLabelSuppressed) {
      labelSuppressionCountRef.current += 1
      setBoardLabelOpen(false)
    }
  }, [boardLabelSuppressed])
  const recordLabelGesture = (): void => {
    if (!boardLabelSuppressed) {
      labelGestureCountRef.current = labelSuppressionCountRef.current
    }
  }
  const movedHintText = inHeader
    ? t('sidebarPanels.boardHint', 'Open the workspace board here or from More.')
    : t(
        'auto.components.sidebar.SidebarToolbar.87d0064026',
        'Workspace board moved to the bottom bar'
      )

  const handleWorkspaceBoardClick = (): void => {
    movedHint.hide()
    onWorkspaceBoardToggle()
  }

  return (
    <>
      <Tooltip
        open={boardLabelOpen && !boardLabelSuppressed}
        onOpenChange={(open) =>
          setBoardLabelOpen(
            open &&
              !boardLabelSuppressed &&
              labelGestureCountRef.current === labelSuppressionCountRef.current
          )
        }
      >
        <TooltipTrigger
          asChild
          // A hover or focus that starts while the hint is up must not open the label once it fades;
          // preventing these stops Radix from arming its delayed open. A fresh gesture afterwards works.
          onPointerEnter={recordLabelGesture}
          onPointerMove={(event) => {
            if (boardLabelSuppressed) {
              event.preventDefault()
            }
          }}
          onFocus={(event) => {
            recordLabelGesture()
            if (boardLabelSuppressed) {
              event.preventDefault()
            }
          }}
        >
          <Button
            ref={boardButtonRef}
            variant={workspaceBoardOpen || workspaceBoardDragPreviewOpen ? 'secondary' : 'ghost'}
            size="icon-xs"
            type="button"
            aria-label={t('auto.components.sidebar.SidebarToolbar.49f62c5665', 'Workspace board')}
            aria-pressed={workspaceBoardOpen}
            data-workspace-board-trigger=""
            data-workspace-board-preview={workspaceBoardDragPreviewOpen ? 'true' : undefined}
            onClick={handleWorkspaceBoardClick}
            className="text-muted-foreground"
            // Spread only while showing: an undefined value would override Radix's own describedby.
            {...(movedHint.showing ? { 'aria-describedby': movedHintId } : {})}
          >
            <Kanban className="size-3.5" />
          </Button>
        </TooltipTrigger>
        {boardLabelSuppressed ? null : (
          <TooltipContent side="top" sideOffset={4}>
            {workspaceBoardOpen
              ? t('auto.components.sidebar.SidebarToolbar.a30e34eb5c', 'Close workspace board')
              : t('auto.components.sidebar.SidebarToolbar.49f62c5665', 'Workspace board')}
          </TooltipContent>
        )}
      </Tooltip>
      {/* Unmounted outright (no fade) while a rail page hides the button it points at. */}
      {movedHint.listVisible ? (
        <WorkspaceBoardMovedHint
          id={movedHintId}
          open={movedHint.showing}
          anchorRef={boardButtonRef}
        >
          {movedHintText}
        </WorkspaceBoardMovedHint>
      ) : null}
    </>
  )
}

export default SidebarToolbar
