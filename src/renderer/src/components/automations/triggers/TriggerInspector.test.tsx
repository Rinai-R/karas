// @vitest-environment happy-dom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type {
  TriggerRequest,
  TriggerSourceView,
  TriggerTemplate
} from '../../../../../shared/automations/trigger-management'
import { TriggerInspector } from './TriggerInspector'
import type { TriggerDraft } from './trigger-draft'

afterEach(cleanup)

const pull: TriggerTemplate = {
  id: 'example.forge:changes',
  pluginId: 'example.forge',
  source: 'changes',
  description: 'Repository changes',
  mode: 'stream',
  transport: 'pull',
  eventTypes: ['change']
}
const source: TriggerSourceView = {
  id: 'instance:changes',
  templateId: pull.id,
  pluginId: pull.pluginId,
  description: pull.description,
  mode: 'stream',
  enabled: false,
  shadow: true,
  health: 'disabled',
  cursor: null,
  lastAt: null,
  config: { name: 'Changes' }
}

function Inspector({
  current = source,
  template = pull,
  initial,
  send
}: {
  current?: TriggerSourceView
  template?: TriggerTemplate
  initial?: TriggerDraft
  send: (request: TriggerRequest) => Promise<undefined>
}) {
  const [draft, setDraft] = useState<TriggerDraft>(() => initial ?? {})
  return (
    <TriggerInspector
      source={current}
      template={template}
      bots={[]}
      draft={draft}
      setDraft={setDraft}
      busy={false}
      dirty={Object.keys(draft).length > 0}
      onToggle={vi.fn()}
      send={send}
      nameRef={null}
    />
  )
}

const input = (key: string) => screen.getByTestId<HTMLInputElement>(`trigger-${key}`)

it('limits PR watches to the built-in loop, including when a draft contains stale fields', () => {
  const send = vi.fn(async () => undefined)
  const template: TriggerTemplate = {
    id: pull.id,
    pluginId: pull.pluginId,
    source: 'watch',
    description: 'Project watch',
    eventTypes: ['round'],
    mode: 'loop',
    intervalMs: 10_000,
    budgetMs: 60_000,
    maxRounds: 4,
    configFields: [{ key: 'repository', type: 'repo', label: 'Project repository' }]
  }
  const current: TriggerSourceView = {
    ...source,
    mode: 'loop',
    config: { intervalMs: 10_000, budgetMs: 60_000, maxRounds: 4 }
  }
  const { rerender } = render(
    <Inspector
      current={current}
      template={template}
      initial={{ repository: 'acme/service', prNumber: '24' }}
      send={send}
    />
  )
  expect.soft(screen.queryByTestId('trigger-repository')).toBeNull()
  expect.soft(screen.queryByTestId('trigger-prNumber')).toBeNull()
  expect.soft(screen.queryByText(/only when the pull request closes/)).toBeNull()
  fireEvent.change(input('plugin-repository'), { target: { value: 'acme/project' } })
  fireEvent.click(input('save'))
  expect(send).toHaveBeenCalledWith({
    op: 'configure',
    id: current.id,
    patch: { pluginConfig: { repository: 'acme/project' } }
  })
  rerender(
    <Inspector
      current={{ ...current, templateId: 'builtin:loop', pluginId: undefined }}
      template={{ ...template, id: 'builtin:loop', pluginId: undefined }}
      send={send}
    />
  )
  expect(input('repository').value).toBe('acme/service')
  expect(input('prNumber').value).toBe('24')
})

it('allows renaming a pull source with an omitted interval and shows one minute on reopen', async () => {
  const send = vi.fn(async (_request: TriggerRequest) => undefined)
  const { unmount } = render(<Inspector send={send} />)
  fireEvent.change(input('name'), { target: { value: 'Daily changes' } })
  expect(input('intervalMs').checkValidity()).toBe(true)
  fireEvent.click(input('save'))
  await waitFor(() => expect(send).toHaveBeenCalledTimes(1))
  const [request] = send.mock.calls[0]
  if (request.op !== 'configure') {
    throw new Error('Expected a configuration request')
  }
  unmount()
  render(
    <Inspector
      current={{ ...source, config: { ...source.config, ...request.patch } }}
      send={send}
    />
  )
  expect(input('name').value).toBe('Daily changes')
  expect(input('intervalMs').value).toBe('1')
  expect(input('intervalMs-unit').textContent).toBe('min')
  fireEvent.change(input('intervalMs'), { target: { value: '2' } })
  fireEvent.change(input('intervalMs'), { target: { value: '1' } })
  expect(input('save').disabled).toBe(true)
})

it('repairs a disabled upgraded source using only current fields and the latest valid values', () => {
  const send = vi.fn(async () => undefined)
  const current = {
    ...source,
    health: 'Unknown trigger field: repo',
    config: {
      intervalMs: 10_000,
      pluginConfig: { repo: 'acme/service', active: false, limit: 0, scope: 'old' }
    }
  }
  const template: TriggerTemplate = {
    ...pull,
    configFields: [
      { key: 'project', type: 'repo', label: 'Project', required: true },
      { key: 'active', type: 'boolean', label: 'Include drafts' },
      { key: 'limit', type: 'number', label: 'Limit' },
      { key: 'scope', type: 'string', label: 'Scope' }
    ]
  }
  const { rerender } = render(
    <Inspector
      current={current}
      template={template}
      initial={{ pluginConfig: { repo: 'acme/old' } }}
      send={send}
    />
  )
  expect(input('enabled').disabled).toBe(true)
  expect(input('save').disabled).toBe(true)
  fireEvent.change(input('plugin-project'), { target: { value: 'acme/app' } })
  rerender(
    <Inspector
      current={{
        ...current,
        config: {
          ...current.config,
          pluginConfig: { ...current.config.pluginConfig, scope: 'new' }
        }
      }}
      template={template}
      send={send}
    />
  )
  fireEvent.click(input('save'))
  expect(send).toHaveBeenCalledWith({
    op: 'configure',
    id: source.id,
    patch: { pluginConfig: { project: 'acme/app', active: false, limit: 0, scope: 'new' } }
  })
})

it('can save a repair before enabling when the last field has been removed', () => {
  const send = vi.fn(async () => undefined)
  const current = {
    ...source,
    health: 'Unknown trigger field: repo',
    config: { intervalMs: 10_000, pluginConfig: { repo: 'acme/service' } }
  }
  render(<Inspector current={current} send={send} />)
  expect(input('enabled').disabled).toBe(true)
  fireEvent.click(input('save'))
  expect(send).toHaveBeenCalledWith({ op: 'configure', id: source.id, patch: { pluginConfig: {} } })
})
