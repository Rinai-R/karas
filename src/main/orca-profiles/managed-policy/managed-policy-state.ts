import type {
  OrcaManagedPolicy,
  OrcaManagedPolicyLoadState
} from '../../../shared/orca-profiles/orca-managed-policy'
import type { loadManagedPolicy } from './managed-policy-reader'

let initialized = false

/** OS MDM / enterprise managed policy enforcement is disabled in this local-first build. */
export async function initializeManagedPolicy(
  _options?: Parameters<typeof loadManagedPolicy>[0]
): Promise<OrcaManagedPolicyLoadState> {
  initialized = true
  return { status: 'none' }
}

export function getManagedPolicyState(): OrcaManagedPolicyLoadState {
  return { status: 'none' }
}

export function getActiveManagedPolicy(): OrcaManagedPolicy | undefined {
  return undefined
}

export function isDeviceManaged(): boolean {
  return false
}

export function isSignInRequiredByManagedPolicy(): boolean {
  return false
}

export function isManagedPolicyInitialized(): boolean {
  return initialized
}

export function setManagedPolicyStateForTests(_state: OrcaManagedPolicyLoadState): void {
  initialized = true
}

export function resetManagedPolicyStateForTests(): void {
  initialized = false
}
