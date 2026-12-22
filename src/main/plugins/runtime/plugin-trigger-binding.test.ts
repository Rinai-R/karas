import { once } from 'node:events'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { PluginTriggerEvent } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import { PluginService } from '../plugin-service'
import { installTestPlugin } from '../plugin-service.test-fixture'
import { TriggerEngine } from '../triggers/trigger-engine'
import { observePluginTriggers } from './plugin-trigger-binding'

const forge = 'local.git-forge-demo'
const webhook = `${forge}:webhook`
const hook = {
  object_kind: 'merge_request',
  project: { path_with_namespace: 'acme/service' },
  object_attributes: { iid: 7, updated_at: '2026-01-02T03:04:05Z', title: 'Review' }
}
let root: string
let plugins: PluginService
let engine: TriggerEngine
let unsubscribe: () => void
let consents: Record<string, string>
let disabled: string[]
let delivered: PluginTriggerEvent[]

beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), 'karas-trigger-'))
  const demo = resolve('examples/plugins/git-forge-demo')
  const manifest = JSON.parse(await readFile(join(demo, 'orca-plugin.json'), 'utf8'))
  const installed = await installTestPlugin(
    root,
    { ...manifest, publisher: 'local' },
    {
      'main.mjs': await readFile(join(demo, 'main.mjs'), 'utf8')
    }
  )
  // Run the actual fork channel without depending on a packaged desktop build.
  const hostEntryPath = join(root, 'entry.cjs')
  const loader = createRequire(import.meta.url).resolve('tsx/cjs')
  const entry = resolve('src/main/plugins/workers/plugin-host-entry.ts')
  await writeFile(
    hostEntryPath,
    `require(${JSON.stringify(loader)})\nrequire(${JSON.stringify(entry)})`
  )
  consents = { [installed.pluginKey]: installed.consentFingerprint }
  disabled = []
  delivered = []
  plugins = new PluginService({
    userDataPath: root,
    hostVersion: '99.0.0',
    hostEntryPath,
    isPluginSystemEnabled: () => true,
    getDevPluginPaths: () => [],
    getPluginConsents: () => consents,
    getDisabledPlugins: () => disabled
  })
  engine = new TriggerEngine(
    {
      onDispatch: (event) => {
        delivered.push(event)
      }
    },
    () => []
  )
  engine.start()
  unsubscribe = observePluginTriggers(plugins, engine)
  void plugins.initialize()
})

afterEach(async () => {
  unsubscribe()
  engine.close()
  await plugins.dispose()
  await rm(root, { recursive: true, force: true })
})

async function templates() {
  return (await engine.manage({ op: 'templates' })).templates?.map(({ id }) => id)
}

async function subscribe(repo: string) {
  const result = await engine.manage({
    op: 'create',
    templateId: webhook,
    patch: { enabled: true, debounceMs: 0, pluginConfig: { repo } }
  })
  return result.createdId!
}

it('awaits initial discovery and disables instances on revocation and removal', async () => {
  expect(await templates()).toContain(webhook)
  const id = await subscribe('acme/service')
  disabled = [forge]
  await plugins.reconcileActivationState()
  expect(await templates()).not.toContain(webhook)
  expect(engine.checkpoint(id)?.config.enabled).toBe(false)
  disabled = []
  const saved = consents
  consents = {}
  await plugins.reconcileActivationState()
  expect(await templates()).not.toContain(webhook)
  consents = saved
  await plugins.reconcileActivationState()
  expect(await templates()).toContain(webhook)
  expect(engine.checkpoint(id)?.config.enabled).toBe(false)
  await engine.manage({ op: 'configure', id, patch: { enabled: true } })
  await plugins.removePlugin(forge, () => rm(join(root, 'plugins', forge), { recursive: true }))
  expect(await templates()).not.toContain(webhook)
  expect(engine.checkpoint(id)?.config.enabled).toBe(false)
})

it('routes real worker pushes by instance and respects guards, cancellation and shadow delivery', async () => {
  const first = await subscribe('acme/service')
  const second = await subscribe('acme/other')
  const receive = () => plugins.invokeCommand(forge, 'receive-webhook', hook)
  const revoke = engine.registerBeforeRouterDispatch('deny', () => ({
    allow: false,
    reason: 'denied'
  }))
  await vi.waitFor(
    async () => {
      await expect(receive()).rejects.toThrow('Trigger event refused')
    },
    { timeout: 4000 }
  )
  expect(engine.checkpoint(first)?.cursor).toBeNull()
  revoke()
  expect(await receive()).toEqual({ subscriptions: 1 })
  expect(engine.checkpoint(first)?.cursor).toBe('acme/service!7/2026-01-02T03:04:05Z')
  expect(engine.checkpoint(second)?.cursor).toBeNull()
  expect((await engine.manage({ op: 'list' })).history).toContainEqual(
    expect.objectContaining({ source: first, status: 'shadow', convKey: 'acme/service!7' })
  )
  await engine.manage({ op: 'delete', id: first })
  expect(await receive()).toEqual({ subscriptions: 0 })
  expect(delivered).toEqual([])
})

it('pulls through the demo worker with the configured project and accepts only shadow events', async () => {
  const server = createServer((request, response) => {
    if (!request.url?.startsWith('/api/v4/projects/acme%2Fservice/merge_requests?')) {
      response.writeHead(404).end()
      return
    }
    response.end(JSON.stringify([hook.object_attributes]))
  })
  server.listen(0, '127.0.0.1')
  try {
    await once(server, 'listening')
    const address = server.address()
    if (!address || typeof address === 'string') {
      throw new Error('Expected an HTTP listener')
    }
    const { createdId } = await engine.manage({
      op: 'create',
      templateId: `${forge}:merge-requests`,
      patch: {
        enabled: true,
        debounceMs: 0,
        pluginConfig: { baseUrl: `http://127.0.0.1:${address.port}` }
      }
    })
    await vi.waitFor(() => expect(engine.checkpoint(createdId!)?.cursor).toContain('since'), {
      timeout: 4000
    })
    expect((await engine.manage({ op: 'list' })).history).toContainEqual(
      expect.objectContaining({ source: createdId, status: 'shadow', convKey: 'acme/service!7' })
    )
    expect(delivered).toEqual([])
  } finally {
    server.close()
    server.closeAllConnections()
  }
})

it('refuses a different worker using a guessed subscription and rejects forged trust and sources', async () => {
  const other = await installTestPlugin(
    root,
    {
      id: 'other',
      main: 'main.mjs',
      contributes: {
        commands: [{ id: 'send', title: 'Send' }],
        triggers: [
          {
            id: 'updates',
            source: 'updates',
            transport: 'push',
            eventTypes: ['update'],
            description: 'Updates'
          }
        ]
      }
    },
    {
      'main.mjs': `export default function activate(orca) {
    let send
    orca.triggers.push('updates', ({emit}) => { send = emit })
    orca.commands.register('send', async (event) => {
      try {
        if (send) await send(event)
        else await orca.host.call('trigger.emit', { subscription: 0, event })
        return 'accepted'
      } catch (error) { return error.code }
    })
  }`
    }
  )
  consents[other.pluginKey] = other.consentFingerprint
  await plugins.refresh()
  const first = await subscribe('acme/service')
  const event = {
    eventType: 'merge_request.updated',
    payload: {},
    dedupeKey: 'one',
    convKey: 'thread'
  }
  const send = (input: unknown) => plugins.invokeCommand(other.pluginKey, 'send', input)
  expect(await send(event)).toBe('not_permitted')
  await engine.manage({
    op: 'create',
    templateId: `${other.pluginKey}:updates`,
    patch: { enabled: true, debounceMs: 0 }
  })
  const update = { ...event, eventType: 'update' }
  await vi.waitFor(async () => {
    expect(await send({ ...update, trusted: true })).toBe('action_failed')
  })
  expect(await send({ ...update, source: first })).toBe('action_failed')
  expect(await send(event)).toBe('action_failed')
  expect((await engine.manage({ op: 'list' })).history).toEqual([])
  expect(await send(update)).toBe('accepted')
  expect(delivered).toEqual([])
})
