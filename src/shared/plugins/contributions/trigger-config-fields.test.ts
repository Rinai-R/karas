import { expect, it } from 'vitest'
import { pluginManifestSchema } from '../manifest/plugin-manifest'
import { pluginUpdateAccessGrowth } from '../approval/plugin-update-access-growth'
import { pluginApprovalGrants } from '../approval/plugin-cli-approval'
import { triggerRequestSchema, validateTriggerConfig } from '../../automations/trigger-management'
import { pluginTriggerContributionSchema } from './plugin-trigger-contribution'

const options = [
  { label: 'Merge request', value: 'mr' },
  { label: 'Issue', value: 'issue' }
]
const fields = [
  { key: 'repo', type: 'repo', label: 'Repository', required: true },
  { key: 'host', type: 'url', label: 'Server', defaultValue: 'https://git.example.com' },
  { key: 'title', type: 'string', label: 'Title', validation: { minLength: 1, maxLength: 8 } },
  { key: 'token', type: 'secretRef', label: 'Credential' },
  { key: 'delay', type: 'duration', label: 'Delay', validation: { min: 1000 } },
  { key: 'ratio', type: 'number', label: 'Ratio', validation: { min: 0, max: 1 } },
  { key: 'drafts', type: 'boolean', label: 'Drafts', defaultValue: true },
  { key: 'primary', type: 'select', label: 'Primary', options },
  { key: 'events', type: 'multiselect', label: 'Events', options, defaultValue: ['mr'] }
]
const declaration = {
  id: 'reviews',
  source: 'forge',
  description: 'Review requests',
  eventTypes: ['mr', 'issue'],
  configFields: fields
}
const template = pluginTriggerContributionSchema.parse(declaration)

it('includes new trigger templates in installation consent and upgrade review', () => {
  const base = {
    manifestVersion: 2,
    id: 'forge',
    publisher: 'example',
    name: 'Forge',
    version: '1.0.0',
    execution: 'declarative',
    engines: { orca: '>=1.4.291' },
    description: 'Reviews',
    license: 'MIT'
  }
  const contributes = {
    triggers: [{ ...declaration, mode: 'schedule', cron: '0 9 * * *', title: 'Daily reviews' }]
  }
  expect(pluginManifestSchema.safeParse({ ...base, execution: 'data', contributes }).success).toBe(
    false
  )
  const installed = pluginManifestSchema.parse(base)
  const next = pluginManifestSchema.parse({ ...base, contributes })
  expect(pluginApprovalGrants(next).contributions).toContainEqual({
    kind: 'triggers',
    name: 'Daily reviews'
  })
  expect(pluginUpdateAccessGrowth(installed, next).contributions).toContain('triggers')
})

it('keeps defaults independent across disabled drafts and requires a target before activation', () => {
  const first = validateTriggerConfig(template, undefined, false)
  expect(first).toEqual({ host: 'https://git.example.com', drafts: true, events: ['mr'] })
  if (Array.isArray(first.events)) {
    first.events.push('issue')
  }
  expect(() => validateTriggerConfig(template, {}, true)).toThrow('repo')
  const config = {
    repo: 'acme/service',
    drafts: false,
    token: 'forge-readonly',
    ratio: 0,
    delay: 1000,
    primary: 'issue',
    title: 'Review'
  }
  expect(validateTriggerConfig(template, config, true)).toEqual({
    ...config,
    events: ['mr'],
    host: 'https://git.example.com'
  })
})

it.each<NonNullable<Parameters<typeof validateTriggerConfig>[1]>>([
  { repo: '../service' },
  { host: 'file:///etc' },
  { host: 'https://user@git.example.com' },
  { token: 'inline value' },
  { delay: 999 },
  { delay: 1000.5 },
  { title: 'oversized' },
  { ratio: 1.01 },
  { drafts: 'true' },
  { events: ['unknown'] },
  { events: ['mr', 'mr'] },
  { primary: ['mr'] },
  { foreign: false }
])('rejects invalid draft values %o', (config) => {
  expect(() => validateTriggerConfig(template, config, false)).toThrow()
})

it.each([
  { key: 'constructor' },
  { key: '__proto__' },
  { key: 'host' },
  { type: 'select' },
  { type: 'multiselect', options: [...options, ...options] },
  { type: 'select', options, defaultValue: 'missing' },
  { validation: { minLength: 20, maxLength: 10 } },
  { type: 'number', validation: { min: 2, max: 1 } },
  { type: 'number', defaultValue: '0' }
])('rejects invalid template fields before registration %o', (patch) => {
  expect(
    pluginTriggerContributionSchema.safeParse({
      ...declaration,
      configFields: [{ ...fields[0], ...patch }, ...fields.slice(1)]
    }).success
  ).toBe(false)
})

it('only accepts data fields on instance management requests', () => {
  const request = {
    op: 'create',
    templateId: 'forge:reviews',
    patch: { name: ' Service ', pluginConfig: { repo: 'acme/service' } }
  }
  expect(triggerRequestSchema.parse(request)).toMatchObject({ patch: { name: 'Service' } })
  for (const patch of [
    { enabled: true, defaultTrusted: true },
    { name: ' ' },
    { pluginConfig: { constructor: 'value' } },
    { pluginConfig: { nested: { value: 1 } } }
  ]) {
    expect(triggerRequestSchema.safeParse({ ...request, patch }).success).toBe(false)
  }
})
