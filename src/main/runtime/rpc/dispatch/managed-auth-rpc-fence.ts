import type { OrcaManagedAuthGateState } from '../../../../shared/orca-profiles/orca-managed-policy'
import type { RpcEnvelopeMeta, RpcRequest, RpcResponse } from '../core'

const MANAGED_GATE_ALLOWED_PREFIXES = ['orcaAccount.']
// `status.get` is called first by `karas auth login` before `orcaAccount.signIn.start`.
const MANAGED_GATE_ALLOWED_METHODS = new Set(['status.get'])

export function isRpcMethodAllowedUnderManagedGate(methodName: string): boolean {
  if (MANAGED_GATE_ALLOWED_METHODS.has(methodName)) {
    return true
  }
  return MANAGED_GATE_ALLOWED_PREFIXES.some((prefix) => methodName.startsWith(prefix))
}

export function managedAuthGateErrorMessage(gate: OrcaManagedAuthGateState): string {
  switch (gate.reason) {
    case 'policy-invalid':
      return `Karas is locked because the device's organization policy is invalid (${gate.error ?? 'unknown error'}). Contact your IT administrator.`
    case 'org-switch-required':
      return 'Switch to an organization approved for this device before using Karas (`karas auth login`).'
    case 'org-mismatch':
      return 'Karas is managed by your organization. Sign in with an account belonging to an approved organization (`karas auth login`).'
    case 'offline-grace-expired':
      return 'Your organization session needs to be refreshed online. Reconnect to the internet and sign in again (`karas auth login`).'
    case 'sign-in-required':
    case undefined:
      return 'Sign in is required by your organization before using Karas (`karas auth login`).'
  }
}

export function managedAuthRpcFence(
  _request: RpcRequest,
  _meta: RpcEnvelopeMeta
): RpcResponse | null {
  return null
}
