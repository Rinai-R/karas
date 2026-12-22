import { readPaneKeyTimestampRecord } from '../../../../../shared/agent-session/view/pane-key-timestamp-record'
import type { PersistedUIState } from '../../../../../shared/orca-profiles/persisted-ui-state-types'
import type { FeatureInteractionState } from '../../../../../shared/feature-education/interactions/feature-interactions'
import type { ContextualTourId } from '../../../../../shared/feature-education/contextual-tours/contextual-tours'
import { normalizeFeatureInteractions } from '../../../../../shared/feature-education/interactions/feature-interactions'
import { normalizeContextualTourIds } from '../../../../../shared/feature-education/contextual-tours/contextual-tours'
import type { UISlice } from './ui-slice-contract'

export function mergeFeatureInteractionState(
  current: FeatureInteractionState,
  incoming: PersistedUIState['featureInteractions']
): FeatureInteractionState {
  const currentNormalized = normalizeFeatureInteractions(current)
  const incomingNormalized = normalizeFeatureInteractions(incoming)
  const merged: FeatureInteractionState = { ...currentNormalized }
  for (const [id, incomingRecord] of Object.entries(incomingNormalized)) {
    const currentRecord = currentNormalized[id as keyof FeatureInteractionState]
    merged[id as keyof FeatureInteractionState] = currentRecord
      ? {
          firstInteractedAt: Math.min(
            currentRecord.firstInteractedAt,
            incomingRecord.firstInteractedAt
          ),
          interactionCount: Math.max(
            currentRecord.interactionCount,
            incomingRecord.interactionCount
          )
        }
      : incomingRecord
  }
  return merged
}

export function mergeContextualTourSeenIds(
  current: readonly ContextualTourId[],
  incoming: PersistedUIState['contextualToursSeenIds']
): ContextualTourId[] {
  const merged = new Set<ContextualTourId>(normalizeContextualTourIds(current))
  for (const id of normalizeContextualTourIds(incoming)) {
    merged.add(id)
  }
  return [...merged]
}

/** One-shot notices: only an explicit true counts as seen or dismissed. */
export function hydrateOneShotNoticesSeen(
  ui: PersistedUIState
): Pick<
  UISlice,
  | 'usageEmptyStateDismissed'
  | 'codexTerminalServerIsolationNoticeSeen'
  | 'botFollowUpsChangeNoticeSeen'
  | 'codexSharedSettingsNoticeSeen'
  | 'worktreeCardsIntroNoticeSeen'
  | 'worktreeCardsV2IntroNoticeSeen'
  | 'worktreeCardsMinimalDisplayIntroSeen'
  | 'claudeDiffPanelNoticeSeen'
> {
  return {
    // Default false so existing users still see the usage CTA.
    usageEmptyStateDismissed: ui.usageEmptyStateDismissed === true,
    codexTerminalServerIsolationNoticeSeen: ui.codexTerminalServerIsolationNoticeSeen === true,
    botFollowUpsChangeNoticeSeen: ui.botFollowUpsChangeNoticeSeen === true,
    codexSharedSettingsNoticeSeen: ui.codexSharedSettingsNoticeSeen === true,
    worktreeCardsIntroNoticeSeen: ui.worktreeCardsIntroNoticeSeen === true,
    worktreeCardsV2IntroNoticeSeen: ui.worktreeCardsV2IntroNoticeSeen === true,
    worktreeCardsMinimalDisplayIntroSeen: ui.worktreeCardsMinimalDisplayIntroSeen === true,
    claudeDiffPanelNoticeSeen: ui.claudeDiffPanelNoticeSeen === true
  }
}

// Keep all valid input until verified aliases have had a chance to move.
export function hydrateAgentReadState(
  ui: PersistedUIState
): Pick<
  UISlice,
  'acknowledgedAgentsByPaneKey' | 'activityClearedAtByPaneKey' | 'manuallyUnreadTurnsByPaneKey'
> {
  return {
    acknowledgedAgentsByPaneKey: readPaneKeyTimestampRecord(ui.acknowledgedAgentsByPaneKey),
    activityClearedAtByPaneKey: readPaneKeyTimestampRecord(ui.activityClearedAtByPaneKey),
    manuallyUnreadTurnsByPaneKey: readPaneKeyTimestampRecord(ui.manuallyUnreadTurnsByPaneKey)
  }
}
