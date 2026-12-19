import type { HostClientStoreEntry } from '../connection/host-entry-opener'
import type { StableLogicalRpcClient } from '../connection/stable-logical-rpc-client'
import { isRemoteConnectionPath } from '../remote-link/path'

export function shouldPreserveActiveRelay(
  entry: HostClientStoreEntry | undefined,
  logical: Partial<StableLogicalRpcClient> | undefined
): boolean {
  const path = logical?.getActivePath?.()
  return Boolean(
    entry &&
    entry.state !== 'auth-failed' &&
    !logical?.isPairingRejected?.() &&
    (path === 'relay' || (entry.state === 'connected' && isRemoteConnectionPath(path)))
  )
}
