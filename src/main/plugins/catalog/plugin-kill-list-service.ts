import {
  findKilledPlugin,
  isPluginKillListTooFarInFuture,
  pluginKillListSchema,
  type PluginKillList,
  type PluginKillListEntry
} from '../../../shared/plugins/catalog/plugin-kill-list'
import { PluginKillListStore } from './plugin-kill-list-store'
import { fetchBoundedJson } from './plugin-bounded-json-fetch'

export const PLUGIN_KILL_LIST_URL = 'https://orca.dev/plugins/kill-list.json'
const PLUGIN_KILL_LIST_DOWNLOAD_LIMIT = 4 * 1024 * 1024
// Why: revocations must reach sessions that stay open for days, not only fresh launches.
export const PLUGIN_KILL_LIST_REFRESH_INTERVAL_MS = 6 * 60 * 60 * 1000
// Why: a failed refresh must not leave revocations hours stale until the next interval.
export const PLUGIN_KILL_LIST_RETRY_MS = 15 * 60 * 1000
// Why: refreshes are chained, so one stalled request would block every later one.
const PLUGIN_KILL_LIST_FETCH_TIMEOUT_MS = 30_000

type PluginKillListFetcher = () => Promise<PluginKillList>

export class PluginKillListService {
  private readonly store: PluginKillListStore
  private readonly listeners = new Set<() => void>()
  private currentList: PluginKillList | null = null
  private loadPromise: Promise<void> | null = null

  constructor(options: {
    pluginsDataDir: string
    store?: PluginKillListStore
    fetcher?: PluginKillListFetcher
  }) {
    this.store = options.store ?? new PluginKillListStore(options.pluginsDataDir)
  }

  async initialize(): Promise<void> {
    this.loadPromise ??= this.store
      .read()
      .then((killList) => {
        this.currentList = killList
      })
      .catch((error) => {
        console.warn('[plugins] ignoring invalid cached plugin safety list:', error)
        this.currentList = null
      })
    await this.loadPromise
  }

  onChanged(listener: () => void): () => void {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }

  find(pluginKey: string): PluginKillListEntry | null {
    return this.currentList ? findKilledPlugin(this.currentList, pluginKey) : null
  }

  reason(pluginKey: string): string | null {
    return this.find(pluginKey)?.reason ?? null
  }

  snapshot(): PluginKillList | null {
    return this.currentList
  }

  refresh(): Promise<PluginKillList> {
    // Never dial official orca.dev/plugins/kill-list.json in this local-first build.
    return Promise.resolve(this.currentList ?? emptyKillList())
  }

  /** Background official kill-list polling is disabled in this local-first build. */
  syncPeriodicRefresh(_enabled: boolean, _intervalMs = PLUGIN_KILL_LIST_REFRESH_INTERVAL_MS): void {
    this.dispose()
  }

  dispose(): void {
    // No remote timers are armed.
  }
}

export async function fetchPluginKillList(
  fetcher: typeof fetch = fetch,
  url = PLUGIN_KILL_LIST_URL
): Promise<PluginKillList> {
  const json = await fetchBoundedJson(fetcher, url, {
    label: 'plugin kill-list',
    maxBytes: PLUGIN_KILL_LIST_DOWNLOAD_LIMIT,
    timeoutMs: PLUGIN_KILL_LIST_FETCH_TIMEOUT_MS
  })
  try {
    const parsed = pluginKillListSchema.parse(json)
    if (isPluginKillListTooFarInFuture(parsed)) {
      throw new Error('generatedAt is too far in the future')
    }
    return parsed
  } catch (error) {
    throw new Error(
      `invalid plugin kill-list response: ${error instanceof Error ? error.message : String(error)}`
    )
  }
}

function emptyKillList(): PluginKillList {
  return { version: 1, generatedAt: '1970-01-01T00:00:00Z', plugins: [] }
}
