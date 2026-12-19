import type { QueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import { AppState } from 'react-native'
import { flushKeptBotRecords } from '../bots/kept-server-bot-listings'
import { hydrateKeptHomeComputers } from './bots/kept-home-computers'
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
    const subscription = AppState.addEventListener('change', (state) => {
      if (state === 'active') {
        void hydrateKeptHomeComputers(
          hostCatalog.map((host) => host.id),
          true
        )
      } else {
        flushKeptBotRecords()
      }
    })
    return () => subscription.remove()
  }, [hostCatalog])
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
