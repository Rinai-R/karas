// @vitest-environment happy-dom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it } from 'vitest'
import type { TriggerSourceView } from '../../../../../shared/automations/trigger-management'
import type { TriggerConfigField } from '../../../../../shared/plugins/contributions/plugin-trigger-contribution'
import { TriggerPluginField } from './TriggerPluginField'
import { editPluginField, pluginFieldIssue, triggerPatch, type TriggerDraft } from './trigger-draft'

afterEach(cleanup)

const source: TriggerSourceView = {
  id: 'instance:deploy',
  templateId: 'local.forge:changes',
  description: 'Repository changes',
  mode: 'stream',
  enabled: false,
  shadow: true,
  health: 'disabled',
  lastAt: null,
  cursor: null,
  config: {
    pluginConfig: { repo: 'acme/service', delay: 30_000, limit: 3, active: true, kinds: ['check'] }
  }
}

const fields: TriggerConfigField[] = [
  { key: 'repo', type: 'repo', label: 'Repository', required: true },
  { key: 'delay', type: 'duration', label: 'Delay' },
  { key: 'limit', type: 'number', label: 'Limit', validation: { min: 0, max: 5 } },
  { key: 'active', type: 'boolean', label: 'Include drafts' },
  {
    key: 'kinds',
    type: 'multiselect',
    required: true,
    label: 'Events',
    options: [
      { value: 'check', label: 'Checks' },
      { value: 'issue', label: 'Issues' }
    ]
  },
  {
    key: 'target',
    type: 'select',
    label: 'Branch',
    options: [
      { value: 'main', label: 'Main' },
      { value: 'release', label: 'Release' }
    ]
  },
  { key: 'endpoint', type: 'url', label: 'Endpoint' },
  { key: 'ref', type: 'secretRef', label: 'Credential' },
  { key: 'filter', type: 'string', label: 'Filter' }
]

function Form({ current }: { current: TriggerSourceView }) {
  const [draft, setDraft] = useState<TriggerDraft>({})
  const config = current.config.pluginConfig
  return (
    <>
      {fields.map((field) => {
        const edit = draft.pluginConfig?.[field.key]
        return (
          <TriggerPluginField
            key={field.key}
            field={field}
            disabled={false}
            value={edit === undefined ? config?.[field.key] : edit}
            onChange={(value) => setDraft(editPluginField(draft, config, field, value))}
          />
        )
      })}
      <output data-testid="patch">
        {JSON.stringify(triggerPatch(draft, current, { configFields: fields }))}
      </output>
    </>
  )
}

it('keeps field types and merges edits over a refreshed snapshot, including zero and false', () => {
  const { rerender } = render(<Form current={source} />)
  fireEvent.change(screen.getByLabelText('Delay'), { target: { value: '0.125' } })
  fireEvent.change(screen.getByLabelText('Limit'), { target: { value: '0' } })
  fireEvent.click(screen.getByRole('switch', { name: 'Include drafts' }))
  fireEvent.click(screen.getByRole('checkbox', { name: 'Issues' }))
  fireEvent.change(screen.getByLabelText('Filter'), { target: { value: 'release' } })
  rerender(
    <Form
      current={{
        ...source,
        config: { pluginConfig: { ...source.config.pluginConfig, repo: 'ops/deploy-scripts' } }
      }}
    />
  )
  expect(JSON.parse(screen.getByTestId('patch').textContent!)).toEqual({
    pluginConfig: {
      repo: 'ops/deploy-scripts',
      delay: 125,
      limit: 0,
      active: false,
      kinds: ['check', 'issue'],
      filter: 'release'
    }
  })
})

it('validates repository, URL, reference and multiselect edits before submission and drops reverted edits', () => {
  render(<Form current={source} />)
  for (const [label, invalid, original] of [
    ['Repository', '../service', 'acme/service'],
    ['Endpoint', 'https://user@git.example.com', ''],
    ['Credential', 'invalid reference', ''],
    ['Limit', '6', '3']
  ]) {
    const input = screen.getByLabelText(label)
    fireEvent.change(input, { target: { value: invalid } })
    expect(input.getAttribute('aria-invalid')).toBe('true')
    fireEvent.change(input, { target: { value: original } })
    expect(input.getAttribute('aria-invalid')).toBe('false')
  }
  fireEvent.click(screen.getByRole('checkbox', { name: 'Checks' }))
  expect(screen.getByRole('group', { name: 'Events' }).getAttribute('aria-invalid')).toBe('true')
  fireEvent.click(screen.getByRole('checkbox', { name: 'Checks' }))
  expect(JSON.parse(screen.getByTestId('patch').textContent!)).toEqual({})
})

it('rejects stale choices after a template changes the available options', () => {
  const field: TriggerConfigField = {
    key: 'target',
    type: 'select',
    label: 'Branch',
    options: [{ value: 'main', label: 'Main' }]
  }
  expect(pluginFieldIssue(field, 'release')).toBe('invalidField')
  expect(pluginFieldIssue(field, 'main')).toBeNull()
  const draft = editPluginField({}, { target: 'release' }, field, null)
  expect(
    triggerPatch(
      draft,
      { ...source, config: { pluginConfig: { target: 'release', limit: 2 } } },
      { configFields: fields }
    )
  ).toEqual({ pluginConfig: { limit: 2 } })
})
