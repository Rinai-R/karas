import { afterEach, expect, it, vi } from 'vitest'
import { TriggerEngine } from './trigger-engine'
import {
  triggerRequestSchema,
  type TriggerSnapshot
} from '../../../shared/automations/trigger-management'
import type { TriggerConfigField } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { RuntimeRpcSuccess } from '../../../shared/remote-runtime/rpc/runtime-rpc-envelope'
import {
  normalizeCommandPositionals,
  parseArgs,
  validateCommandAndFlags
} from '../../../cli/arguments/args'
import { dispatch } from '../../../cli/dispatch/dispatch'
import { RuntimeClient } from '../../../cli/runtime/client'
import { AUTOMATION_COMMAND_SPECS } from '../../../cli/specs/automations'

const paths = AUTOMATION_COMMAND_SPECS.map(({ path }) => path)

afterEach(() => {
  vi.restoreAllMocks()
})

function triggerCli(engine: TriggerEngine) {
  const client = new RuntimeClient('/unused', undefined, null, null, 'karas')
  vi.spyOn(client, 'call').mockImplementation(async (method, params) => {
    if (method !== 'automation.triggers') {
      throw new Error(`Unexpected RPC ${method}`)
    }
    const request = triggerRequestSchema.parse(JSON.parse(JSON.stringify(params)))
    return {
      id: 'request',
      ok: true,
      result: await engine.manage(request),
      _meta: { runtimeId: 'host' }
    }
  })
  const stdout = vi.spyOn(console, 'log').mockImplementation(() => {})
  return async (...args: string[]) => {
    const argv = ['automations', 'triggers', ...args, '--json']
    const parsed = normalizeCommandPositionals(
      AUTOMATION_COMMAND_SPECS,
      parseArgs(argv, paths, AUTOMATION_COMMAND_SPECS)
    )
    validateCommandAndFlags(AUTOMATION_COMMAND_SPECS, parsed)
    const { commandPath, flags } = parsed
    stdout.mockClear()
    await dispatch(commandPath, { client, flags, cwd: '/unused', json: flags.has('json') })
    const response: RuntimeRpcSuccess<TriggerSnapshot> = JSON.parse(stdout.mock.calls[0][0])
    return response.result
  }
}

it('round-trips plugin settings, preview history and deletion by instance ID through --json', async () => {
  const engine = new TriggerEngine({}, () => [])
  const run = triggerCli(engine)
  const template = 'example.forge:push'
  const configFields: TriggerConfigField[] = [
    { key: 'repo', type: 'repo', label: 'Repository', required: true },
    { key: 'drafts', type: 'boolean', label: 'Drafts' },
    { key: 'limit', type: 'number', label: 'Limit' },
    {
      key: 'events',
      type: 'multiselect',
      label: 'Events',
      options: [
        { label: 'Opened', value: 'open' },
        { label: 'Closed', value: 'close' }
      ]
    }
  ]
  try {
    engine.start()
    engine.registerPlugin('example.forge', '1.0.0', [
      {
        id: 'push',
        source: 'forge',
        mode: 'stream',
        transport: 'push',
        description: 'Forge',
        eventTypes: ['push'],
        configFields
      }
    ])
    const templates = await run('templates')
    expect(templates.templates?.find(({ id }) => id === template)).toMatchObject({
      pluginId: 'example.forge',
      mode: 'stream',
      eventTypes: ['push'],
      configFields
    })
    const config = { repo: 'acme/service', drafts: false, limit: 3, events: ['open', 'close'] }
    const created = await run(
      'create',
      '--template',
      template,
      '--name',
      'Service changes',
      '--config',
      JSON.stringify(config),
      '--disabled',
      '--debounce-ms',
      '0'
    )
    const id = created.createdId
    if (!id) {
      throw new Error('Missing trigger instance ID')
    }
    expect((await run('list')).sources.find((source) => source.id === id)).toMatchObject({
      name: 'Service changes',
      templateId: template,
      enabled: false,
      removable: true,
      config: { pluginConfig: config, debounceMs: 0 }
    })
    const edited = await run(
      'configure',
      id,
      '--name',
      'Deploy changes',
      '--config',
      '{"repo":"ops/deploy-scripts"}',
      '--enabled'
    )
    const source = edited.sources.find((entry) => entry.id === id)
    expect(source).toMatchObject({ name: 'Deploy changes', enabled: true, shadow: true })
    expect(source?.config.pluginConfig).toEqual({ repo: 'ops/deploy-scripts' })
    const preview = await run('test', id, '--key', 'sample')
    expect(preview.history[0]).toMatchObject({
      source: id,
      status: 'dry-run',
      convKey: 'test/preview/sample'
    })
    expect((await run('health')).history).toEqual(preview.history)
    const deleted = await run('delete', id)
    expect(deleted.sources.some((entry) => entry.id === id)).toBe(false)
    expect((await run('templates')).templates?.some((entry) => entry.id === template)).toBe(true)
  } finally {
    engine.close()
  }
})

it('can create with template defaults and switch only that schedule to an interval', async () => {
  const engine = new TriggerEngine({}, () => [{ id: 'review', name: 'Review' }])
  const run = triggerCli(engine)
  try {
    engine.start()
    const { createdId, sources } = await run('create', '--template', 'builtin:schedule')
    if (!createdId) {
      throw new Error('Missing schedule instance ID')
    }
    const original = sources.find(({ id }) => id === 'builtin:schedule')
    const edited = await run(
      'configure',
      createdId,
      '--interval-ms',
      '60000',
      '--bot',
      'review',
      '--prompt',
      'Check status',
      '--enabled'
    )
    expect(edited.sources.find(({ id }) => id === createdId)?.config).toMatchObject({
      cron: null,
      intervalMs: 60000,
      botId: 'review',
      prompt: 'Check status',
      enabled: true
    })
    expect(edited.sources.find(({ id }) => id === 'builtin:schedule')).toEqual(original)
  } finally {
    engine.close()
  }
})

it('rejects malformed or nested plugin settings without echoing their contents', async () => {
  const engine = new TriggerEngine({}, () => [])
  const run = triggerCli(engine)
  try {
    for (const config of ['{"key":"sensitive"', '["sensitive"]', '{"key":{"value":"sensitive"}}']) {
      await expect(run('configure', 'builtin:schedule', '--config', config)).rejects.toMatchObject({
        code: 'invalid_argument',
        message: expect.stringMatching(/^(?!.*sensitive).*--config/)
      })
    }
  } finally {
    engine.close()
  }
})
