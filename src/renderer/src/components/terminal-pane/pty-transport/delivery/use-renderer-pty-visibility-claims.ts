import { isRemoteRuntimePtyId } from '../../../../../../shared/remote-runtime/remote-runtime-pty-id'
import { useEffect, useRef } from 'react'
import type { PtyTransport } from '../pty-transport-types'
import {
  releaseRendererPtyVisibilityClaim,
  setRendererPtyVisibilityClaim
} from './pty-renderer-delivery-claims'

type VisibilityTransport = Pick<PtyTransport, 'getPtyId'>

export function useRendererPtyVisibilityClaims({
  paneTransportsRef,
  terminalManager,
  rendererVisible
}: {
  paneTransportsRef: React.RefObject<ReadonlyMap<number, VisibilityTransport>>
  /** The manager's identity scopes claim lifetime. */
  terminalManager: object | null
  rendererVisible: boolean
}): void {
  const claimsRef = useRef<Map<number, VisibilityTransport> | null>(null)
  // Releasing on every hide would send hidden twice, once for release and once for acquisition.
  useEffect(() => {
    if (!terminalManager) {
      return
    }
    const claims = new Map<number, VisibilityTransport>()
    claimsRef.current = claims
    return () => {
      for (const transport of claims.values()) {
        releaseRendererPtyVisibilityClaim(transport)
      }
      claimsRef.current = null
    }
  }, [terminalManager, paneTransportsRef])

  useEffect(() => {
    const claims = claimsRef.current
    if (!terminalManager || !claims) {
      return
    }
    const transports = paneTransportsRef.current
    for (const [paneId, transport] of claims) {
      if (transports.get(paneId) !== transport) {
        releaseRendererPtyVisibilityClaim(transport)
        claims.delete(paneId)
      }
    }
    for (const [paneId, transport] of transports) {
      const ptyId = transport.getPtyId()
      if (!ptyId || isRemoteRuntimePtyId(ptyId)) {
        if (claims.delete(paneId)) {
          releaseRendererPtyVisibilityClaim(transport)
        }
        continue
      }
      claims.set(paneId, transport)
      setRendererPtyVisibilityClaim(transport, ptyId, rendererVisible)
    }
  }, [terminalManager, rendererVisible, paneTransportsRef])
}
