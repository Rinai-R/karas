import { z } from 'zod'
import { lazyZodSchema } from '../../schema/lazy-zod-schema'

const keySchema = lazyZodSchema(() =>
  z
    .string()
    .regex(/^[A-Za-z][A-Za-z0-9_-]{0,63}$/)
    .refine((key) => !Object.hasOwn(Object.prototype, key) && key !== 'prototype')
)
const valueSchema = lazyZodSchema(() =>
  z.union([
    z.string().max(4096),
    z.number(),
    z.boolean(),
    z.array(z.string().min(1).max(128)).max(64)
  ])
)
export const pluginConfigSchema = lazyZodSchema(() =>
  z.record(keySchema, valueSchema).refine((values) => Object.keys(values).length <= 32)
)

const fieldSchema = lazyZodSchema(() => {
  const label = z.string().trim().min(1).max(128)
  const length = z.number().int().min(0).max(4096)
  return z.strictObject({
    key: keySchema,
    label,
    type: z.enum([
      'string',
      'url',
      'number',
      'duration',
      'boolean',
      'select',
      'multiselect',
      'secretRef',
      'repo'
    ]),
    description: z.string().max(512).optional(),
    placeholder: z.string().max(256).optional(),
    required: z.boolean().optional(),
    options: z
      .array(z.strictObject({ label, value: label }))
      .min(1)
      .max(64)
      .optional(),
    defaultValue: valueSchema.optional(),
    validation: z
      .strictObject({
        min: z.number().optional(),
        max: z.number().optional(),
        minLength: length.optional(),
        maxLength: length.optional()
      })
      .optional()
  })
})
export type TriggerConfigField = z.infer<typeof fieldSchema>
type Config = z.infer<typeof pluginConfigSchema>

export function validFieldValue(field: TriggerConfigField, value: Config[string]): boolean {
  if (!valueSchema.safeParse(value).success) {
    return false
  }
  const { min, max, minLength, maxLength } = field.validation ?? {}
  const choice = (option: string) => field.options?.some((entry) => entry.value === option) === true
  if (typeof value === 'number') {
    if (
      field.type === 'duration' &&
      (!Number.isInteger(value) || value < 0 || value > 2147483647)
    ) {
      return false
    }
    return (
      (field.type === 'number' || field.type === 'duration') &&
      value >= (min ?? -Infinity) &&
      value <= (max ?? Infinity)
    )
  }
  if (typeof value === 'boolean') {
    return field.type === 'boolean'
  }
  if (value.length < (minLength ?? 0) || value.length > (maxLength ?? 4096)) {
    return false
  }
  if (Array.isArray(value)) {
    return (
      field.type === 'multiselect' &&
      (!field.required || value.length > 0) &&
      new Set(value).size === value.length &&
      value.every(choice)
    )
  }
  if (!value.trim() && field.required) {
    return false
  }
  switch (field.type) {
    case 'string':
      return true
    case 'select':
      return choice(value)
    case 'secretRef':
      return /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$/.test(value)
    case 'url': {
      if (!URL.canParse(value)) {
        return false
      }
      const url = new URL(value)
      return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password
    }
    case 'repo':
      return (
        /^[\w.-]+\/[\w.-]+$/.test(value) &&
        value.split('/').every((part) => part !== '.' && part !== '..')
      )
    case 'number':
    case 'duration':
    case 'boolean':
    case 'multiselect':
      return false
  }
}

export const triggerConfigFieldsSchema = lazyZodSchema(() =>
  z
    .array(fieldSchema)
    .max(32)
    .refine((fields) => {
      if (new Set(fields.map((field) => field.key)).size !== fields.length) {
        return false
      }
      return fields.every((field) => {
        const { validation, options, type, defaultValue } = field
        if ((type === 'select' || type === 'multiselect') !== Boolean(options)) {
          return false
        }
        if (options && new Set(options.map((option) => option.value)).size !== options.length) {
          return false
        }
        if (validation) {
          const { min, max, minLength, maxLength } = validation
          if ((min ?? -Infinity) > (max ?? Infinity) || (minLength ?? 0) > (maxLength ?? 4096)) {
            return false
          }
          if (
            (min !== undefined || max !== undefined) &&
            type !== 'number' &&
            type !== 'duration'
          ) {
            return false
          }
          if (
            (minLength !== undefined || maxLength !== undefined) &&
            ['number', 'duration', 'boolean'].includes(type)
          ) {
            return false
          }
        }
        return defaultValue === undefined || validFieldValue(field, defaultValue)
      })
    }, 'Invalid trigger fields, options, constraints or defaults')
)

export function validateTriggerConfig(
  template: { configFields?: TriggerConfigField[] },
  config: Config | undefined,
  enabled: boolean
): Config {
  const values = pluginConfigSchema.parse(config ?? {})
  const fields = template.configFields ?? []
  for (const key of Object.keys(values)) {
    if (!fields.some((field) => field.key === key)) {
      throw new Error(`Unknown trigger field: ${key}`)
    }
  }
  for (const field of fields) {
    const value = values[field.key] ?? field.defaultValue
    if (value === undefined) {
      if (enabled && field.required) {
        throw new Error(`Missing trigger field: ${field.key}`)
      }
      continue
    }
    if (!validFieldValue(field, value)) {
      throw new Error(`Invalid trigger field: ${field.key}`)
    }
    values[field.key] = Array.isArray(value) ? [...value] : value
  }
  return values
}
