// All main/IPC telemetry shares shutdown → sampling → burst cap → consent → validation → capture ordering. Cap before settings reads to bound renderer flood cost; disable person profiles per capture because the Node SDK lacks an init-time equivalent.

import type * as events from '../../shared/telemetry/telemetry-event-classification'
import type { OptInVia } from '../../shared/telemetry/schemas/telemetry-property-schemas'
import type { Store } from '../persistence/loading-store/store'
import type { GlobalSettings } from '../../shared/settings/global-settings-types'
import { resetBurstCapsForSession } from './burst-cap'
import { resetEventSamplingForSession } from './event-sampling'
import { telemetryWithOptIn } from './consent'
import type { StartScheduler } from './posthog-client-start'
import { trackedDashboardActiveDays } from './agent-dashboard-active-days'
import { setRolloutInstallId } from '../updater/rollout/rollout-flags'

export { shouldOptOutSdkAtInit } from './posthog-transport'

// Compile-time feature flag; permanently disabled in this local-first build.
// NOTE: config/scripts/verify-telemetry-constants.mjs greps `const TELEMETRY_ENABLED = true|false`; keep that shape or update its regex.
const TELEMETRY_ENABLED = false

let storeRef: Store | null = null

export function initTelemetry(store: Store, _scheduleStart: StartScheduler): void {
  // Retain Store for local cohort settings (installId, onboarding cohort); never transmit telemetry.
  storeRef = store
  setRolloutInstallId(store.getSettings().telemetry?.installId ?? null)
  resetBurstCapsForSession()
  resetEventSamplingForSession()
  trackedDashboardActiveDays.clear()
}

export const isTelemetryInitialized = (): boolean => storeRef !== null

export const telemetrySettings = (): GlobalSettings['telemetry'] | undefined =>
  storeRef?.getSettings().telemetry

/** Telemetry transmission is permanently disabled in this local-first build. */
export function isTelemetryEnabled(): boolean {
  return TELEMETRY_ENABLED
}

export function onTelemetryAvailable(_listener: () => void): () => void {
  return () => {}
}

export function track<N extends events.EventName>(_name: N, _props: events.EventProps<N>): boolean {
  return TELEMETRY_ENABLED
}

export async function setOptIn(_via: OptInVia, _optedIn: boolean): Promise<void> {
  if (!storeRef) {
    return
  }
  const settings = storeRef.getSettings()
  storeRef.updateSettings(
    { telemetry: telemetryWithOptIn(settings, false) },
    { notifyListeners: true }
  )
}

export async function persistBannerAcknowledgeWithoutEmitting(): Promise<void> {
  if (!storeRef) {
    return
  }
  const settings = storeRef.getSettings()
  storeRef.updateSettings(
    { telemetry: telemetryWithOptIn(settings, false) },
    { notifyListeners: true }
  )
}

export function trackAppOpenedOnce(): void {
  // No-op: outbound telemetry is disabled.
}

export async function shutdownTelemetry(): Promise<void> {
  // No-op: no telemetry SDK is initialized.
}

export function _setStoreForTests(store: Store | null): void {
  storeRef = store
}
