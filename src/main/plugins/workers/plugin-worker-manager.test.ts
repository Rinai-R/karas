import { setImmediate } from 'node:timers/promises'
import { describe, expect, it, vi } from 'vitest'
import { pluginManifestSchema } from '../../../shared/plugins/manifest/plugin-manifest'
import { buildPluginWorkerSpawnSpec } from './worker-admission/plugin-worker-spawn-spec'
import type { PluginWorkerHandle } from './parent-process/plugin-host-process-types'
import { PluginWorkerManager } from './plugin-worker-manager'
import type { PluginWorkerFactory } from './worker-supervision/plugin-worker-startup'

const spec = {
  pluginKey: 'samples.demo',
  rootDir: '/plugins/samples.demo',
  mainEntry: 'worker.js',
  grantedCapabilities: []
}

const handle: PluginWorkerHandle = {
  commands: [],
  invokeCommand: async () => undefined,
  deliverEvent: () => undefined,
  requestFromPanel: async () => undefined,
  runHook: async () => undefined,
  runTrigger: async () => {
    throw new Error('unexpected trigger request')
  },
  notifyDataChanged: () => undefined,
  lastActivityAt: () => 0,
  inFlightCount: () => 0,
  dispose: async () => undefined,
  kill: () => undefined,
  onExit: () => undefined
}

function pullSpec(index: number) {
  const id = `feed-${index}`
  return buildPluginWorkerSpawnSpec(
    {
      pluginKey: `samples.${id}`,
      rootDir: `/plugins/samples.${id}`,
      isDev: false,
      contentHash: 'content',
      consentFingerprint: 'approved',
      manifest: pluginManifestSchema.parse({
        manifestVersion: 1,
        id,
        publisher: 'samples',
        name: 'Feed',
        version: '1.0.0',
        engines: { orca: '>=1.0.0' },
        pluginApi: 1,
        capabilities: [],
        main: 'worker.js',
        contributes: {
          triggers: [
            {
              id: 'updates',
              source: 'feed',
              description: 'Feed updates',
              eventTypes: ['update'],
              transport: 'pull',
              intervalMs: 60_000
            }
          ]
        }
      })
    },
    []
  )
}

function pollingManager(maxActive: number, now: () => number) {
  return new PluginWorkerManager({
    entryPath: '',
    maxActive,
    workerFactory: async () => {
      let lastActivity = now()
      return {
        ...handle,
        lastActivityAt: () => lastActivity,
        runTrigger: async () => {
          lastActivity = now()
          return { cursor: String(lastActivity), events: [] }
        },
        invokeCommand: async () => 'done'
      }
    },
    executeHostCall: vi.fn(),
    log: () => () => undefined,
    onWorkerStateChange: () => undefined
  })
}

describe('PluginWorkerManager.ensureActive', () => {
  it('admits a pull worker while regular workers fill the active pool', async () => {
    const manager = pollingManager(1, Date.now)
    try {
      await manager.ensureActive(spec)
      const queued = manager.ensureActive({ ...spec, pluginKey: 'samples.queued' })
      const poller = await Promise.race([manager.ensureActive(pullSpec(1)), setImmediate(null)])
      expect(manager.runningHandle('samples.queued')).toBeNull()
      await manager.deactivate(spec.pluginKey)
      await queued
      expect(poller).not.toBeNull()
    } finally {
      await manager.disposeAll()
    }
  })

  it('admits commands during sustained polling and reaps pollers once polling stops', async () => {
    let now = Date.now()
    const manager = pollingManager(5, () => now)
    const feeds = Array.from({ length: 5 }, (_, index) => pullSpec(index))
    const { signal } = new AbortController()
    try {
      for (let cycle = 0; cycle < 7; cycle++) {
        now += 60_000
        for (const feed of feeds) {
          const worker = await manager.ensureActive(feed)
          await worker.runTrigger(
            {
              contributionId: 'updates',
              transport: 'pull',
              instanceId: feed.pluginKey,
              config: {},
              cursor: null
            },
            signal
          )
        }
        manager.reapIdle(now)
      }
      const command = manager.ensureActive(spec).then((worker) => worker.invokeCommand('refresh'))
      await expect(Promise.race([command, setImmediate(null)])).resolves.toBe('done')
      for (let cycle = 0; cycle < 6; cycle++) {
        now += 60_000
        manager.reapIdle(now)
      }
      for (const feed of feeds) {
        expect(manager.runningHandle(feed.pluginKey)).toBeNull()
      }
    } finally {
      await manager.disposeAll()
    }
  })

  it('starts a fresh activation instead of joining one that is being cancelled', async () => {
    let releaseCancelled!: () => void
    const cancelledSettles = new Promise<void>((resolve) => (releaseCancelled = resolve))
    let starts = 0
    const workerFactory = vi.fn<PluginWorkerFactory>(async (options) => {
      if (++starts > 1) {
        return handle
      }
      await new Promise<void>((resolve) =>
        options.signal.addEventListener('abort', () => resolve(), { once: true })
      )
      await cancelledSettles
      throw new Error('aborted')
    })
    const manager = new PluginWorkerManager({
      entryPath: '',
      workerFactory,
      executeHostCall: vi.fn(),
      log: () => () => undefined,
      onWorkerStateChange: () => undefined
    })

    const first = manager.ensureActive(spec)
    const firstSettled = first.catch(() => undefined)
    await vi.waitFor(() => expect(workerFactory).toHaveBeenCalledTimes(1))
    const stopped = manager.deactivate(spec.pluginKey)
    const second = manager.ensureActive(spec)
    releaseCancelled()
    await Promise.all([stopped, firstSettled])

    await expect(first).rejects.toThrow('plugin worker activation was cancelled')
    await expect(second).resolves.toBe(handle)
    await manager.disposeAll()
  })
})
