import type { QueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import type { HostCatalogEntry } from '../host-catalog/host-profile'
import { restoreHomeQueries } from './home-query-restore'

/** Restores the paired computers' stored Home rows once, so the first frame shows their last counts. */
export function useHomeStoredCountsRestore(
  queryClient: QueryClient,
  hostCatalog: readonly HostCatalogEntry[]
): void {
  // Starts once the first desktop list is up, so its keychain read doesn't compete with the list's. Call
  // it before Home's queries, whose observers then join this batched read instead of each reading its own
  // row. A computer paired later has no stored counts.
  const storeRestoredRef = useRef(false)
  useEffect(() => {
    if (storeRestoredRef.current || hostCatalog.length === 0) {
      return
    }
    storeRestoredRef.current = true
    void restoreHomeQueries(
      queryClient,
      hostCatalog.map((host) => host.id)
    )
  }, [hostCatalog, queryClient])
}
