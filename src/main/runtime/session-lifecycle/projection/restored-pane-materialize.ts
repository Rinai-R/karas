// Reattach the stored terminal when possible. A replacement starts a shell in the saved directory.

import { holderOfTabList } from '../../session-tabs/person/person-workspace-target'
import type { OrcaRuntimeWithAgentSessionResumeOwnership as AgentSessionResume } from './agent-session-resume-ownership'
import { OrcaRuntimeWithBuildHeadlessMobileSessionBrowserTabs } from './build-headless-mobile-session-browser-tabs'
import { parseAppSshPtyId } from '../../../../shared/remote-runtime/ssh/ssh-pty-id'
import { isWorktreeTerminalsSleepingError } from '../../../../shared/workspace/lifecycle/workspace-sleep'
import { storedPaneBindingForTab } from './stored-pane-binding'
import { claimMovedPaneHistorySession } from './moved-pane-history-claim'
import type { RuntimeMobileSessionCreateTerminalResult } from '../../../../shared/remote-runtime/session-graph/runtime-session-contracts'
import type { RuntimeMobileSessionTerminalTab } from '../../../../shared/remote-runtime/session-graph/runtime-mobile-session-tab-contracts'
import { buildHeadlessMobileSessionTerminalTabs } from '../../terminal/surface/mobile-session-terminal-projection'
import {
  PaneStarter,
  type RestoredPane,
  type StartedPty,
  type RestoredPaneStartPlan,
  type RestoredPaneTrigger
} from '../../terminal/recovery/restored-pane-start'
import { isPublishedHeld, reopenHeldPanes } from '../../terminal/recovery/held-pane-reopen'
import { reopenNewerDaemonTerminals } from '../../../daemon/providers/routing/daemon-newer-protocol-hold'
import type { NewerDaemonReopenResult } from '../../../../shared/terminal/daemon/newer-daemon-hold'
import type { WorkspaceLayoutStream } from '../../terminal/surface/workspace-layout-stream'
import { makePaneKey } from '../../../../shared/workspace-layout/stable-pane-id'

export abstract class OrcaRuntimeWithRestoredPaneStart extends OrcaRuntimeWithBuildHeadlessMobileSessionBrowserTabs {
  protected abstract commitWorkspaceSessionEdit(
    ...args: Parameters<AgentSessionResume['commitWorkspaceSessionEdit']>
  ): ReturnType<AgentSessionResume['commitWorkspaceSessionEdit']>

  abstract subscribeWorkspaceLayouts(
    listener: Parameters<WorkspaceLayoutStream['subscribe']>[0]
  ): ReturnType<WorkspaceLayoutStream['subscribe']>

  private restoredPanes: PaneStarter | null = null

  /** Publishes the pane's start status (layout-owner build): starting, clear, or failed with its reason. */
  protected abstract showRestoredPaneStart(
    paneKey: string,
    start: 'starting' | 'clear' | { failed: unknown }
  ): void

  /** Drops a `starting` status no bind or failure replaced (layout-owner build). */
  protected abstract endRestoredPaneStarting(paneKey: string): void

  /** Whether the pane is held on `boundPtyId` (layout-owner build). */
  protected abstract isRestoredPaneHeld(paneKey: string, boundPtyId: string | undefined): boolean

  /** Start once if no terminal exists; all workspace wakes and non-window restore triggers use this in main-owned layouts. Null if main no longer holds the pane. */
  ensureRestoredPaneStarted(
    pane: RestoredPane,
    trigger: RestoredPaneTrigger = {}
  ): Promise<StartedPty | null> {
    return this.paneStarter().ensureStarted(pane, trigger)
  }

  /** A window tab's first start, under the same per-pane gate as every other start of the pane. */
  protected startPaneWith<T>(
    pane: RestoredPane,
    run: () => Promise<T>,
    ptyIdOf: (result: T) => string | null | undefined
  ): Promise<T> | null {
    return this.paneStarter().startWith(pane, run, ptyIdOf)
  }

  /** What a view attaching to the pane finds once its in-flight start settled (layout-owner build). */
  protected async settledPaneStart(
    pane: RestoredPane
  ): Promise<{ ptyId: string | null | undefined; consumed: boolean }> {
    const starter = this.paneStarter()
    const paneKey = makePaneKey(pane.tabId, pane.leafId)
    await starter.settled(paneKey)
    const bound = this.storedPaneBinding(pane)
    return {
      ptyId: bound === null ? null : (starter.liveStart(paneKey) ?? bound),
      consumed: bound !== null && starter.isSpent(pane, bound)
    }
  }

  /** Every start of a main-owned pane goes through this one per-pane starter. */
  protected paneStarter(): PaneStarter {
    this.restoredPanes ??= new PaneStarter({
      boundPtyId: (target) => this.storedPaneBinding(target),
      isLive: (ptyId) => this.ptysById.get(ptyId)?.connected === true,
      isHeld: (target, bound) => this.isRestoredPaneHeld(`${target.tabId}:${target.leafId}`, bound),
      starting: (target) =>
        this.showRestoredPaneStart(`${target.tabId}:${target.leafId}`, 'starting'),
      failed: (target, error) =>
        this.showRestoredPaneStart(`${target.tabId}:${target.leafId}`, { failed: error }),
      startEnded: (target) => this.endRestoredPaneStarting(`${target.tabId}:${target.leafId}`),
      clearStatus: (target) =>
        this.showRestoredPaneStart(`${target.tabId}:${target.leafId}`, 'clear'),
      start: (...args) => this.startRestoredPaneTerminal(...args)
    })
    return this.restoredPanes
  }

  /** Starts a restored pane in place from main's layout. */
  protected async startRestoredPaneTerminal(
    target: RestoredPane,
    plan: RestoredPaneStartPlan,
    startTrigger: RestoredPaneTrigger
  ): Promise<StartedPty> {
    this.hydrateHeadlessMobileSessionTabsFromWorkspaceSession(target.worktreeId)
    // Read main's layout: relaunch clients may ask before graph sync, and projections are absent while a window is attached.
    const session = this.getWorkspaceSessionForWorktree(target.worktreeId)
    const tab = session
      ? buildHeadlessMobileSessionTerminalTabs(
          target.worktreeId,
          session.tabsByWorktree?.[target.worktreeId] ?? [],
          session,
          false,
          this.store?.getWorkspaceSession?.()
        ).find(
          (candidate) =>
            candidate.parentTabId === target.tabId && candidate.leafId === target.leafId
        )
      : undefined
    if (!tab) {
      throw new Error('tab_not_found')
    }
    const started = await this.materializePendingMobileSessionTerminal(target.worktreeId, tab, {
      ...startTrigger,
      sessionId: plan.sessionId,
      // Main's frames draw its pane; a reveal could reach the window after the user closed the tab.
      presentation: 'background' as const
    })
    // Use the registered start id; its durable bind may still be in flight, but delivery must already resolve its handle.
    if (!started.tab.ptyId || !this.ptysById.has(started.tab.ptyId)) {
      throw new Error('terminal_not_started')
    }
    return { id: started.tab.ptyId, startupCwdFallback: started.startupCwdFallback }
  }

  /** The pane's stored terminal; undefined while unbound, null once main no longer holds it. */
  protected storedPaneBinding(pane: RestoredPane): string | null | undefined {
    return storedPaneBindingForTab(
      pane,
      (w, t) => this.getWorkspaceSessionHostIdsForTab(w, t),
      (hostId) => this.store?.getWorkspaceSession?.(hostId),
      (w) => this.getWorkspaceSessionForWorktree(w)
    )
  }

  /** Main is stopping this terminal to restart its pane: its earlier start no longer stands. */
  forgetRestoredPaneStart(ptyId: string): void {
    this.restoredPanes?.forget(ptyId)
  }

  /** Whether main's layout binds the pane to this terminal now: a view's ack names its current one. */
  isRestoredPaneBoundTo(pane: RestoredPane, ptyId: string): boolean {
    return this.storedPaneBinding(pane) === ptyId
  }

  /** Layout-owner build: a paired desktop's Reopen of the panes main publishes held. */
  reopenHeldTerminalPanes(panes: readonly RestoredPane[]): Promise<NewerDaemonReopenResult> {
    // Why the published layout: its status is the one the desktop's banner showed.
    const { snapshot, unsubscribe } = this.subscribeWorkspaceLayouts(() => {})
    unsubscribe()
    const published = snapshot.map((entry) => entry.layout)
    return reopenHeldPanes(panes, {
      isHeld: (pane) => isPublishedHeld(published, pane),
      stopNewerDaemons: () => reopenNewerDaemonTerminals().then((result) => result.reopened),
      start: async (pane) => (await this.ensureRestoredPaneStarted(pane))?.id ?? null
    })
  }

  /** The user's Start on panes main held for a stopped WSL distro: each starts as the user's act. */
  async startWslHeldTerminalPanes(panes: readonly RestoredPane[]): Promise<{ started: boolean }> {
    const results = await Promise.allSettled(
      panes.map((pane) => this.ensureRestoredPaneStarted(pane, { wslUserAct: true }))
    )
    return { started: results.every((r) => r.status === 'fulfilled' && r.value) }
  }

  protected async materializePendingMobileSessionTerminal(
    worktreeId: string,
    tab: RuntimeMobileSessionTerminalTab,
    trigger: RestoredPaneTrigger & { sessionId?: string; presentation?: 'background' }
  ): Promise<RuntimeMobileSessionCreateTerminalResult> {
    const { automatic = false, targetsHost = false, sessionId, wslUserAct } = trigger
    const session = this.getWorkspaceSessionForWorktree(worktreeId)
    const home = `id:${holderOfTabList(worktreeId).home}`
    const resolveLaunchScope = () =>
      this.resolveTerminalWorkspaceLaunchScope(home, undefined, { wslUserAct })
    const hostId = this.getWorkspaceSessionHostIdForWorktree(worktreeId)
    try {
      const claim = await claimMovedPaneHistorySession({
        worktreeId,
        tab,
        session,
        resolveLaunchScope,
        commitSessionEdit: (e) => this.commitWorkspaceSessionEdit(hostId, e),
        store: this.store,
        storedSessionId: sessionId
      })
      const created = await this.createRuntimeOwnedMobileSessionTerminal(
        worktreeId,
        targetsHost,
        undefined,
        {
          identity: { tabId: tab.parentTabId, leafId: tab.leafId, sessionId: claim.sessionId },
          cwd: tab.startupCwd,
          ...(trigger.presentation ? { presentation: trigger.presentation } : {}),
          targetGroupId: trigger.targetGroupId,
          ...(wslUserAct ? { wslUserAct } : {}),
          ...(automatic ? { refuseSleptWorktree: true } : {}),
          ...(!targetsHost ? { surfaceOwner: false as const } : {}),
          reopensPane: true
        }
      )
      if (created.tab.ptyId) {
        await claim.persistSiblingRestoreBindings()
      }
      return created
    } catch (err) {
      if (
        !(automatic && isWorktreeTerminalsSleepingError(err)) &&
        sessionId &&
        parseAppSshPtyId(sessionId)
      ) {
        // Expired SSH reattach clears durable bindings before this headless snapshot necessarily drops the old id.
        this.hydrateHeadlessMobileSessionTabsFromWorkspaceSession(worktreeId, { force: true })
      }
      throw err
    }
  }
}
