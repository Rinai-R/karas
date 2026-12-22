import type { GlobalSettings } from '../settings/global-settings-types'
import type { KeybindingActionId, KeybindingOverrides } from './types'

const NO_UNAVAILABLE_ACTIONS: readonly KeybindingActionId[] = []
const AGENT_DASHBOARD_OFF: readonly KeybindingActionId[] = ['dashboard.toggle']

/** Actions whose feature is switched off: their saved chords stay stored but must not claim keys. */
export function getUnavailableKeybindingActionIds(
  settings: Pick<GlobalSettings, 'experimentalAgentDashboardPopout'> | null | undefined
): readonly KeybindingActionId[] {
  return settings?.experimentalAgentDashboardPopout === true
    ? NO_UNAVAILABLE_ACTIONS
    : AGENT_DASHBOARD_OFF
}

/** The overrides that may claim keys: unavailable actions' saved chords unbound, the same map when none are saved. */
export function maskUnavailableKeybindingOverrides(
  overrides: KeybindingOverrides,
  unavailableActionIds: readonly KeybindingActionId[]
): KeybindingOverrides {
  const masked = unavailableActionIds.filter((actionId) => (overrides[actionId]?.length ?? 0) > 0)
  if (masked.length === 0) {
    return overrides
  }
  const dispatchable = { ...overrides }
  for (const actionId of masked) {
    dispatchable[actionId] = []
  }
  return dispatchable
}
