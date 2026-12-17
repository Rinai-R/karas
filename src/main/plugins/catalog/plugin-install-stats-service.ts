import { readFile, stat } from 'node:fs/promises'
import { join } from 'node:path'
import {
  parsePluginInstallStats,
  type PluginInstallStats
} from '../../../shared/plugins/catalog/plugin-install-stats'
import { fetchBoundedJson } from './plugin-bounded-json-fetch'

export const PLUGIN_INSTALL_STATS_URL = 'https://orca.dev/plugins/stats.json'
const PLUGIN_INSTALL_STATS_MAX_BYTES = 2 * 1024 * 1024
const PLUGIN_INSTALL_STATS_FETCH_TIMEOUT_MS = 30_000
export const PLUGIN_INSTALL_STATS_REFRESH_MS = 6 * 60 * 60 * 1000
export const PLUGIN_INSTALL_STATS_RETRY_MS = 15 * 60 * 1000

type PluginInstallStatsFetcher = () => Promise<PluginInstallStats>

/**
 * Local-only cached install counts for catalog plugins. Remote orca.dev polling is disabled.
 */
export class PluginInstallStatsService {
  private readonly filePath: string
  private readonly listeners = new Set<() => void>()
  private current: PluginInstallStats | null = null
  private loadPromise: Promise<void> | null = null

  constructor(options: {
    pluginsDataDir: string
    isFetchAllowed: () => boolean
    fetcher?: PluginInstallStatsFetcher
    now?: () => number
  }) {
    this.filePath = join(options.pluginsDataDir, 'plugin-install-stats.json')
  }

  onChanged(listener: () => void): () => void {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }

  /** Returns any locally cached counts without making outbound requests. */
  async getInstallCounts(): Promise<Record<string, number>> {
    await this.load()
    return this.current?.installs ?? {}
  }

  async settled(): Promise<void> {
    // No remote refreshes are scheduled.
  }

  private load(): Promise<void> {
    this.loadPromise ??= this.readCache().then(
      (cached) => {
        if (cached) {
          this.current = cached.stats
        }
      },
      (error: unknown) => {
        console.warn('[plugins] ignoring invalid cached plugin install counts:', error)
      }
    )
    return this.loadPromise
  }

  private async readCache(): Promise<{ stats: PluginInstallStats; fetchedAt: number } | null> {
    try {
      const info = await stat(this.filePath)
      if (info.size > PLUGIN_INSTALL_STATS_MAX_BYTES) {
        throw new Error('cached plugin install counts exceed their size limit')
      }
      const stats = parsePluginInstallStats(JSON.parse(await readFile(this.filePath, 'utf8')))
      return { stats, fetchedAt: info.mtimeMs }
    } catch (error) {
      if (error instanceof Error && 'code' in error && error.code === 'ENOENT') {
        return null
      }
      throw error
    }
  }
}

export async function fetchPluginInstallStats(
  fetcher: typeof fetch = fetch,
  url = PLUGIN_INSTALL_STATS_URL
): Promise<PluginInstallStats> {
  const json = await fetchBoundedJson(fetcher, url, {
    label: 'plugin install-stats',
    maxBytes: PLUGIN_INSTALL_STATS_MAX_BYTES,
    timeoutMs: PLUGIN_INSTALL_STATS_FETCH_TIMEOUT_MS
  })
  return parsePluginInstallStats(json)
}
