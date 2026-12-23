// Start facts are live-only and expire on a new binding; failures persist until another start unless a later bind supersedes them.

import { NEWER_DAEMON_HOLD_ERROR } from '../../../../shared/terminal/daemon/newer-daemon-hold'
import { parsePaneKey } from '../../../../shared/workspace-layout/stable-pane-id'
import type {
  PaneLaunchStatus,
  PaneStartStatus,
  PublishedWorkspaceLayout
} from '../../../../shared/workspace-layout/published-layout/workspace-layout-published'
import { bindingOf, PaneLiveFacts } from './pane-live-facts'

export type PaneStartFact = { status: PaneStartStatus; reason?: string }

/** A pane's start status (layout-owner build), given the pane's current binding (`bindingOf`). */
export type PaneStartFactOf = (paneKey: string, binding: string) => PaneStartFact | null

export class PaneStartStatuses extends PaneLiveFacts<PaneStartFact> {}

/** Marks a pane whose terminal is gone as sleeping, unless a start already says how it starts. */
export function markPaneSleeping(
  statuses: PaneStartStatuses | null | undefined,
  paneKey: string
): void {
  if (statuses && !statuses.peek(paneKey)) {
    statuses.set(paneKey, { status: 'sleeping' })
  }
}

/** Clears a stale sleeping status without disturbing active starts, holds or failures. */
export function clearPaneSleeping(
  statuses: PaneStartStatuses | null | undefined,
  paneKey: string
): void {
  if (statuses?.peek(paneKey)?.status === 'sleeping') {
    statuses.clear(paneKey)
  }
}

/** Clears stale sleeping statuses for panes currently bound to a terminal that just became live. */
export function clearSleepingPanesForLivePty(
  statuses: PaneStartStatuses | null | undefined,
  ptyId: string,
  store:
    | {
        getWorkspaceSessionHostIds?: () => readonly string[]
        getWorkspaceSession?: (hostId?: string) => {
          terminalLayoutsByTabId?: Record<string, { ptyIdsByLeafId?: Record<string, string> }>
        }
      }
    | null
    | undefined,
  defaultHostId: string
): void {
  if (!statuses || statuses.size === 0 || !store?.getWorkspaceSession) {
    return
  }
  const sleepingKeys: string[] = []
  for (const [paneKey, fact] of statuses.entries()) {
    if (fact.status === 'sleeping') {
      sleepingKeys.push(paneKey)
    }
  }
  if (sleepingKeys.length === 0) {
    return
  }
  const hostIds = store.getWorkspaceSessionHostIds?.() ?? [defaultHostId]
  for (const paneKey of sleepingKeys) {
    const parsed = parsePaneKey(paneKey)
    if (!parsed) {
      continue
    }
    for (const hostId of hostIds) {
      if (
        store.getWorkspaceSession(hostId)?.terminalLayoutsByTabId?.[parsed.tabId]?.ptyIdsByLeafId?.[
          parsed.leafId
        ] === ptyId
      ) {
        statuses.clear(paneKey)
        break
      }
    }
  }
}

/** The working status a window tab's agent launch starts with, set with the terminal it started. */
export class PaneLaunchStatuses extends PaneLiveFacts<PaneLaunchStatus> {}

export type PaneLaidFact = Partial<PaneStartFact> & {
  launchStatus?: PaneLaunchStatus
}

/** Where a pane's live start facts come from (layout-owner build). */
export type PaneFactSources = {
  paneStartFact?: PaneStartFactOf
  paneLaunchStatus?: (paneKey: string, binding: string) => PaneLaunchStatus | null
}

export function paneStartFactsOf(
  layout: PublishedWorkspaceLayout,
  { paneStartFact: statusOf, paneLaunchStatus: launchStatusOf }: PaneFactSources
): (PaneLaidFact | null)[] {
  if (!statusOf && !launchStatusOf) {
    return []
  }
  return layout.tabs.flatMap((tab) =>
    (tab.terminal?.panes ?? []).map((pane) => {
      const paneKey = `${tab.entityId}:${pane.leafId}`
      const binding = bindingOf(pane)
      const start = statusOf?.(paneKey, binding) ?? null
      const launchStatus = launchStatusOf?.(paneKey, binding) ?? null
      return launchStatus ? { ...start, launchStatus } : start
    })
  )
}

/** `facts` from paneStartFactsOf laid over the layout; the same layout when all are null. */
export function withPaneStartFacts(
  layout: PublishedWorkspaceLayout,
  facts: (PaneLaidFact | null)[]
): PublishedWorkspaceLayout {
  if (facts.every((fact) => fact === null)) {
    return layout
  }
  let index = 0
  return {
    ...layout,
    tabs: layout.tabs.map((tab) =>
      tab.terminal
        ? {
            ...tab,
            terminal: {
              ...tab.terminal,
              panes: tab.terminal.panes.map((pane) => {
                const fact = facts[index++]
                return fact
                  ? {
                      ...pane,
                      ...(fact.status ? { status: fact.status } : {}),
                      ...(fact.reason ? { statusReason: fact.reason } : {}),
                      ...(fact.launchStatus ? { launchStatus: fact.launchStatus } : {})
                    }
                  : pane
              })
            }
          }
        : tab
    )
  }
}

/** Held only while a newer build's service still runs and the pane keeps the terminal it was held on. */
export function isPaneStartHeld(
  statuses: PaneStartStatuses,
  paneKey: string,
  boundPtyId: string | undefined,
  newerDaemonHolding: boolean
): boolean {
  return newerDaemonHolding && statuses.peekBoundTo(paneKey, boundPtyId)?.status === 'held'
}

/** A start that threw: held when a newer build's terminal service may still run it, else failed. */
export function paneStartFailure(error: unknown): PaneStartFact {
  const reason = error instanceof Error ? error.message : String(error)
  return { status: reason === NEWER_DAEMON_HOLD_ERROR ? 'held' : 'failed', reason }
}
