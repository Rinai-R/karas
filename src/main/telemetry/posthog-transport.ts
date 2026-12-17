import type { ConsentState } from './consent'

export const POSTHOG_FLUSH_AT = 20
export const POSTHOG_FLUSH_INTERVAL_MS = 10_000

/** Telemetry transport is permanently removed in this local-first build. */
export function shouldOptOutSdkAtInit(_consent: ConsentState): boolean {
  return true
}
