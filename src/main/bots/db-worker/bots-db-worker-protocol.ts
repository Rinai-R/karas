// Electron-free: shared by the bots DB worker and its client. Requests are namespaced by store, so
// another bot store joins by adding its name and op table.

export const BOTS_DB_STORES = ['items', 'work', 'topics', 'workerReports'] as const

export type BotsDbStoreName = (typeof BOTS_DB_STORES)[number]

export type BotsDbWorkerRequest = {
  id: number
  store: BotsDbStoreName
  /** The store's file: one per profile. */
  path: string
  op: string
  args: unknown[]
}

export type BotsDbWorkerResponse =
  | { id: number; ok: true; value: unknown }
  /** Preserve the store's refusal across the worker boundary. */
  | { id: number; ok: false; error: string; code?: string; data?: unknown }
