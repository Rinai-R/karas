import { spawnWorkerThread } from '../../worker-threads/worker-thread-spawn'
import { WorkerThreadRequestQueue } from '../../worker-threads/worker-thread-request-queue'
import { triggerJournalWorkerSource } from './trigger-journal-worker-source'
import type { TriggerHistory, TriggerPatch } from '../../../shared/automations/trigger-management'
import type { PluginTriggerEvent } from '../../../shared/plugins/contributions/plugin-trigger-contribution'

export type TriggerCheckpoint = {
  deferred?: boolean
  // Original built-ins predate instance metadata and keep their source IDs.
  instance?: {
    templateId: string
    pluginId?: string
    pluginVersion?: string
    mode: 'schedule' | 'loop' | 'stream'
    description: string
  }
  binding?: string
  config: TriggerPatch
  cursor: string | null
  health: string
  start: number
  next: number | null
  rounds: number
}
export type BatchPolicy = {
  binding?: string
  debounceMs?: number
  maxWaitMs?: number
  target?: string
  dryRun?: boolean
  shadow?: boolean
}
export type TriggerBatch = {
  uid: string
  events: PluginTriggerEvent[]
  policy: BatchPolicy
}

type JournalOps = {
  checkpoints: () => Map<string, TriggerCheckpoint>
  cancelAndSave: (source: string, state: TriggerCheckpoint) => void
  save: (source: string, state: TriggerCheckpoint) => void
  delete: (source: string) => void
  activity: () => { last: Map<string, number>; history: TriggerHistory[] }
  record: (source: string, convKey: string, now: number, status: string, detail?: string) => void
  enqueue: (
    event: PluginTriggerEvent,
    policy: BatchPolicy,
    now: number
  ) => { id: number; due: number } | null
  nextDue: () => number | null
  claim: (now: number, id?: number) => { id: number; batch: TriggerBatch } | null
  finish: (id: number, uid: string, status: string, detail?: string) => void
}

type Request = { id: number; op: keyof JournalOps; args: unknown[] }
type Reply = { id: number; error?: string; value: unknown }

export class TriggerJournal {
  private readonly queue: WorkerThreadRequestQueue<Request, Reply>

  async saveEdit(source: string, state: TriggerCheckpoint, previous: TriggerPatch): Promise<void> {
    const edited = state.config
    if (edited === previous) {
      return
    }
    try {
      await this.call('save', source, state)
    } catch (error) {
      if (state.config === edited) {
        state.config = previous
      }
      throw error
    }
  }

  constructor(path: string) {
    this.queue = new WorkerThreadRequestQueue({
      factory: () =>
        spawnWorkerThread(triggerJournalWorkerSource, {
          name: 'karas-journal-sql-writer',
          eval: true,
          workerData: { path }
        }),
      idleTeardownMs: path ? 60000 : 2147483647,
      maxConsecutiveDeaths: 2,
      awaitRetirement: true,
      createUnavailableError: (message) => new Error(message),
      describeTimeout: (ms) => `Trigger journal timed out after ${ms}ms`,
      describeExit: (code) => `Trigger journal exited with code ${code}`,
      describeCrashLoop: (error) => `Trigger journal failed repeatedly: ${error}`,
      onUnavailable: (error) => console.warn('[triggers] journal unavailable', error)
    })
  }

  async call<K extends keyof JournalOps>(
    op: K,
    ...args: Parameters<JournalOps[K]>
  ): Promise<ReturnType<JournalOps[K]>> {
    const response = await this.queue.dispatch((id) => ({ id, op, args }), 15000)
    if (response.error !== undefined) {
      throw new Error(response.error)
    }
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the private worker replies with the result of exactly the requested journal operation.
    return response.value as ReturnType<JournalOps[K]>
  }

  close(): void {
    this.queue.dispose()
  }
}
