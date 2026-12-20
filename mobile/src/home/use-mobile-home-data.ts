import { useRouter, useFocusEffect } from 'expo-router'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { replaceEqualDeep, useQueryClient } from '@tanstack/react-query'
import { warmUpWebShell } from '../../modules/karas-mobile-web-shell/src/index'
import { countAgentsNeedingYouByHost, selectAgentsNeedingYou } from '../agents/agent-list-rows'
import { homeWorktreeCountsKey } from '../host-screen/catalog/host-list-queries'
import { useNow } from '../hooks/use-now'
import {
  loadMobileOnboardingSteps,
  mobileOnboardingDestination
} from '../onboarding/mobile-onboarding-plan'
import {
  selectConnectableHostProfiles,
  sortHostsByLastConnected
} from '../host-catalog/host-catalog-selection'
import { loadHostCatalog } from '../host-catalog/host-store'
import type { HostCatalogEntry } from '../host-catalog/host-profile'
import { hostScopeKey } from '../query/host-query-key'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { useHomeBots } from './bots/use-home-bots'
import { projectHomeHostConnections } from './home-host-connection-projection'
import { useHomeStoredCountsRestore } from './use-home-stored-counts-restore'
import { useHomeUnreachableHosts } from './use-home-unreachable-hosts'
import { useMobileHomeHostConnections } from './use-mobile-home-host-connections'
import { hydrateHomeTabHosts } from './tabs/home-tab-host'
import { homeWslHostRowsQuery, homeWslHostsQuery } from './home-wsl-host-queries'
import { useHomeWorktreeInfo } from './use-home-wsl-agents'

export type MobileHomeData = ReturnType<typeof useMobileHomeData>

// A paired desktop with its client, or none while Home holds no connection to it (disconnected, never opened).
type HomeHost = { hostId: string; client: RpcClient | null }

const EMPTY_HOST_CATALOG: HostCatalogEntry[] = []

export function useMobileHomeData() {
  const router = useRouter()
  const queryClient = useQueryClient()
  // Null until a catalog read succeeds so callers can tell an unauthoritative empty list from zero paired desktops.
  const [loadedHostCatalog, setLoadedHostCatalog] = useState<HostCatalogEntry[] | null>(null)
  const hostCatalog = loadedHostCatalog ?? EMPTY_HOST_CATALOG
  const hostCatalogAuthoritative = loadedHostCatalog !== null
  // Until the catalog read lands, an empty list says nothing; a paired user must not see first-run.
  const [hostCatalogLoaded, setHostCatalogLoaded] = useState(false)
  const onboardingCheckedRef = useRef(false)
  // Drives the agent clock and Home's reads; Home stays mounted under other screens.
  const [homeFocused, setHomeFocused] = useState(false)
  const hosts = useMemo(() => selectConnectableHostProfiles(hostCatalog), [hostCatalog])
  const connections = useMobileHomeHostConnections(hosts, hostCatalog)
  const { allClients, hostLastConnected, hostStates } = connections
  const allClientsRef = useRef(allClients)
  // Every paired desktop keeps its last counts and totals on Home, connected or not.
  const homeHosts = useMemo((): HomeHost[] => {
    const clients = new Map(allClients.map((entry) => [entry.hostId, entry.client]))
    return hosts.map((host) => ({ hostId: host.id, client: clients.get(host.id) ?? null }))
  }, [hosts, allClients])
  // A read from before the desktop's latest connect, or from an earlier launch, can't vouch for agents or usage.
  const isLive = useCallback(
    (hostId: string, readAt: number): boolean => {
      const connectedAt = hostLastConnected[hostId]
      return connectedAt != null && readAt >= connectedAt
    },
    [hostLastConnected]
  )

  useHomeStoredCountsRestore(queryClient, hostCatalog)

  // A hidden Home reads nothing; coming back reads what went stale meanwhile.
  const worktreeInfo = useHomeWorktreeInfo(homeHosts, isLive, homeFocused, hostStates)

  const hasPairedHost = hosts.length > 0
  useEffect(() => {
    if (hasPairedHost) {
      warmUpWebShell()
    }
  }, [hasPairedHost])

  useEffect(() => {
    allClientsRef.current = allClients
  }, [allClients])

  useEffect(() => {
    void hydrateHomeTabHosts()
  }, [])

  useFocusEffect(
    useCallback(() => {
      let stale = false
      setHomeFocused(true)
      void loadHostCatalog()
        // A failed read proves nothing about the desktops; keep the ones already shown.
        .catch((): HostCatalogEntry[] | null => null)
        .then(async (catalog) => {
          if (stale) {
            return
          }
          setHostCatalogLoaded(true)
          if (!catalog) {
            return
          }
          // An unchanged list keeps its identity, so focusing Home again redraws nothing.
          setLoadedHostCatalog((previous) =>
            previous === null ? catalog : replaceEqualDeep(previous, catalog)
          )
          if (catalog.length === 0 || onboardingCheckedRef.current) {
            return
          }
          onboardingCheckedRef.current = true
          const steps = await loadMobileOnboardingSteps()
          if (!stale && steps.length > 0) {
            router.replace(mobileOnboardingDestination(steps))
          }
        })
      return () => {
        stale = true
        setHomeFocused(false)
      }
    }, [router])
  )

  const sortedHosts = useMemo(() => sortHostsByLastConnected(hosts), [hosts])
  const sortedHostCatalog = useMemo(() => sortHostsByLastConnected(hostCatalog), [hostCatalog])
  // One clock for every agent count, so the bots and each computer agree.
  const now = useNow(30_000, homeFocused)
  // The cached rows stay the read's delta base, so the desktop answers with only what changed. Pull to
  // refresh joins a read already out instead of cancelling it.
  const refetchHostAgents = useCallback(
    async (hostId: string): Promise<void> => {
      const entry = allClientsRef.current.find((candidate) => candidate.hostId === hostId)
      if (entry?.client.getState() !== 'connected') {
        return
      }
      await queryClient
        .refetchQueries(
          { queryKey: homeWorktreeCountsKey(hostId), exact: true },
          { cancelRefetch: false, throwOnError: false }
        )
        .catch(() => undefined)
    },
    [queryClient]
  )
  const refreshAgents = useCallback(async (): Promise<void> => {
    // Pull-to-refresh redials hosts that are down (restarting backoff), never one mid-dial.
    for (const entry of allClientsRef.current) {
      const state = entry.client.getState()
      if (state === 'disconnected' || state === 'reconnecting') {
        entry.client.notifyForeground('app-resume')
      }
    }
    await Promise.all(
      allClientsRef.current.map(async (entry) => {
        if (entry.client.getState() !== 'connected') {
          return
        }
        // Pull-to-refresh also recovers missed active WSL relayHostRowsChanged notices or failed row reads.
        await Promise.all([
          refetchHostAgents(entry.hostId),
          queryClient.refetchQueries(
            { queryKey: [...hostScopeKey(entry.hostId), homeWslHostsQuery.family], type: 'active' },
            { cancelRefetch: false, throwOnError: false }
          ),
          queryClient.refetchQueries(
            {
              queryKey: [...hostScopeKey(entry.hostId), homeWslHostRowsQuery.family],
              type: 'active'
            },
            { cancelRefetch: false, throwOnError: false }
          )
        ])
      })
    )
  }, [queryClient, refetchHostAgents])
  // Each computer's row in the computers sheet says how many of its agents wait on you.
  const needsYouByHost = useMemo(
    () =>
      countAgentsNeedingYouByHost(
        selectAgentsNeedingYou({ hosts: sortedHosts, hostStates, worktreeInfo, now })
      ),
    [sortedHosts, hostStates, worktreeInfo, now]
  )
  const connectedHosts = useMemo(
    () => sortedHosts.filter((host) => hostStates[host.id] === 'connected'),
    [sortedHosts, hostStates]
  )
  const hostConnections = useMemo(() => projectHomeHostConnections(allClients), [allClients])
  const { autoConnectHostIds, hostAttempts } = connections
  const unreachableHosts = useHomeUnreachableHosts(
    hosts,
    { autoConnectHostIds, hostAttempts, hostConnections, hostLastConnected, hostStates },
    now
  )
  // A desktop still dialing may yet connect; one Home never dials or gave up on won't.
  const hostsConnecting = hosts.some(
    (host) => hostStates[host.id] !== 'connected' && !unreachableHosts.has(host.id)
  )
  const bots = useHomeBots({
    homeHosts,
    hosts: sortedHosts,
    hostStates,
    unreachableHosts,
    worktreeInfo,
    now,
    subscribed: homeFocused
  })

  return {
    ...connections,
    bots,
    now,
    connectedHosts,
    hostCatalog,
    hostCatalogAuthoritative,
    hostCatalogLoaded,
    hostConnections,
    hostsConnecting,
    needsYouByHost,
    refreshAgents,
    router,
    setHostCatalog: setLoadedHostCatalog,
    sortedHostCatalog,
    sortedHosts,
    unreachableHosts,
    worktreeInfo
  }
}
