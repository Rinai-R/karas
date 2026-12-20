import type { CommandHandler } from '../dispatch/dispatch'
import {
  getOptionalStringFlag,
  getRequiredStringFlag,
  getRequiredStringFlagAllowingEmpty
} from '../arguments/flags'
import { printResult } from '../output/command-result-output'
import { RuntimeClientError } from '../runtime/connection/types'

type SettingsObject = Record<string, unknown>

type SettingsGetResult = { settings: SettingsObject }

type SettingValueResult = { key: string; value: unknown }

type FontRow = { name: string; key: string; value: string }

const FONT_ROWS: readonly { name: string; key: string }[] = [
  { name: 'global', key: 'globalFontFamily' },
  { name: 'interface', key: 'appFontFamily' },
  { name: 'chat', key: 'nativeChatAppearance.fontFamily' },
  { name: 'code', key: 'nativeChatAppearance.codeFontFamily' },
  { name: 'terminal', key: 'terminalFontFamily' },
  { name: 'editor', key: 'editorFontFamily' }
]

function isPlainObject(value: unknown): value is SettingsObject {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function parseKeyPath(key: string): string[] {
  const path = key.split('.')
  if (path.some((segment) => segment.length === 0)) {
    throw new RuntimeClientError('invalid_argument', `--key "${key}" has an empty path segment`)
  }
  return path
}

function readPath(settings: SettingsObject, path: readonly string[]): unknown {
  let current: unknown = settings
  for (const segment of path) {
    if (!isPlainObject(current) || !Object.hasOwn(current, segment)) {
      return undefined
    }
    current = current[segment]
  }
  return current
}

function requireKnownRoot(settings: SettingsObject, root: string): void {
  if (!Object.hasOwn(settings, root)) {
    throw new RuntimeClientError(
      'invalid_argument',
      `Unknown setting "${root}". Run \`karas settings get --json\` to list the settings this host shares.`
    )
  }
}

// Nested writes copy each level so sibling fields of an object setting are kept.
function withPath(target: SettingsObject, path: readonly string[], value: unknown): SettingsObject {
  const [head, ...rest] = path
  if (rest.length === 0) {
    return { ...target, [head]: value }
  }
  const child = target[head]
  if (child !== undefined && !isPlainObject(child)) {
    throw new RuntimeClientError('invalid_argument', `Setting "${head}" is not an object`)
  }
  return { ...target, [head]: withPath(child ?? {}, rest, value) }
}

// JSON first so numbers, booleans and objects keep their type; anything else is a plain string.
function parseSettingValue(raw: string): unknown {
  try {
    return JSON.parse(raw)
  } catch {
    return raw
  }
}

function formatValue(value: unknown): string {
  if (value === undefined) {
    return '(unset)'
  }
  // A cleared string prints as "" rather than nothing.
  return typeof value === 'string' && value ? value : JSON.stringify(value, null, 2)
}

export const SETTINGS_HANDLERS: Record<string, CommandHandler> = {
  'settings get': async ({ client, flags, json }) => {
    const key = getOptionalStringFlag(flags, 'key')
    const response = await client.call<SettingsGetResult>('settings.get')
    if (!key) {
      printResult(response, json, ({ settings }) => JSON.stringify(settings, null, 2))
      return
    }
    const path = parseKeyPath(key)
    requireKnownRoot(response.result.settings, path[0])
    const value = readPath(response.result.settings, path)
    printResult<SettingValueResult>(
      { ...response, result: { key, value: value ?? null } },
      json,
      () => formatValue(value)
    )
  },

  'settings set': async ({ client, flags, json }) => {
    const key = getRequiredStringFlag(flags, 'key')
    const value = parseSettingValue(getRequiredStringFlagAllowingEmpty(flags, 'value'))
    const path = parseKeyPath(key)
    const [root, ...rest] = path
    let update: SettingsObject
    if (rest.length === 0) {
      update = { [root]: value }
    } else {
      const { settings } = (await client.call<SettingsGetResult>('settings.get')).result
      requireKnownRoot(settings, root)
      update = withPath({ [root]: settings[root] }, path, value)
    }
    await client.call('settings.update', update)
    // Re-read: the host trims, clamps and drops cleared values, and update replies omit some keys.
    const after = await client.call<SettingsGetResult>('settings.get')
    const effective = readPath(after.result.settings, path)
    printResult<SettingValueResult>(
      { ...after, result: { key, value: effective ?? null } },
      json,
      () => `${key} = ${formatValue(effective)}`
    )
  },

  'settings fonts': async ({ client, json }) => {
    const response = await client.call<SettingsGetResult>('settings.get')
    const { settings } = response.result
    requireKnownRoot(settings, 'globalFontFamily')
    const fonts: FontRow[] = FONT_ROWS.map(({ name, key }) => {
      const value = readPath(settings, parseKeyPath(key))
      return { name, key, value: typeof value === 'string' ? value : '' }
    })
    printResult({ ...response, result: { fonts } }, json, () => {
      const cells = fonts.map((row) => ({ ...row, shown: row.value || '(inherit)' }))
      const nameWidth = Math.max(...cells.map((row) => row.name.length))
      const valueWidth = Math.max(...cells.map((row) => row.shown.length))
      return cells
        .map(
          (row) =>
            `${row.name.padEnd(nameWidth)}  ${row.shown.padEnd(valueWidth)}  --key ${row.key}`
        )
        .join('\n')
    })
  }
}
