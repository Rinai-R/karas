import { normalizeToolInput } from '../../../../../../shared/native-chat/tools/native-chat-tool-summary'

export type ShellCommandSegment = {
  connector: '$' | '&&' | '||' | ';'
  command: string
}

/** Reads an optional human-readable intent/description from a shell tool call's input (Claude `description`, OMP `i`). */
export function nativeChatCommandDescription(input: unknown): string | null {
  const normalized = normalizeToolInput(input)
  if (!normalized || typeof normalized !== 'object' || Array.isArray(normalized)) {
    return null
  }
  for (const key of ['description', 'i', 'intent']) {
    const value: unknown = Reflect.get(normalized, key)
    if (typeof value === 'string') {
      const trimmed = value.trim()
      if (trimmed.length > 0) {
        return trimmed
      }
    }
  }
  return null
}

/** Formats non-empty structured MCP input fields as bounded JSON for tool flow cards. */
export function structuredToolInputPreview(input: unknown): string | null {
  const normalized = normalizeToolInput(input)
  if (!normalized || typeof normalized !== 'object' || Array.isArray(normalized)) {
    return null
  }
  const entries = Object.entries(normalized).filter(
    ([, value]) => value !== undefined && value !== ''
  )
  if (entries.length === 0) {
    return null
  }
  try {
    const serialized = JSON.stringify(Object.fromEntries(entries), null, 2)
    return serialized.length <= 2400 ? serialized : `${serialized.slice(0, 2400)}\n…`
  } catch {
    return null
  }
}

/**
 * Splits a shell command into top-level chained segments (`&&`, `||`, `;`, or newlines)
 * while respecting single/double quotes, backslash escapes, and `$(...)` / `(...)` nesting.
 */
export function splitChainedShellCommand(raw: string): ShellCommandSegment[] {
  const input = raw.trim()
  if (!input) {
    return []
  }
  const segments: ShellCommandSegment[] = []
  let connector: ShellCommandSegment['connector'] = '$'
  let start = 0
  let inSingle = false
  let inDouble = false
  let parenDepth = 0

  const pushSegment = (end: number): void => {
    const piece = input.slice(start, end).trim()
    if (piece.length > 0) {
      segments.push({ connector, command: piece })
    }
  }

  for (let i = 0; i < input.length; i += 1) {
    const ch = input[i]
    if (inSingle) {
      if (ch === "'") {
        inSingle = false
      }
      continue
    }
    if (ch === '\\' && i + 1 < input.length) {
      i += 1
      continue
    }
    if (inDouble) {
      if (ch === '"') {
        inDouble = false
      }
      continue
    }
    if (ch === "'") {
      inSingle = true
      continue
    }
    if (ch === '"') {
      inDouble = true
      continue
    }
    if (ch === '(') {
      parenDepth += 1
      continue
    }
    if (ch === ')' && parenDepth > 0) {
      parenDepth -= 1
      continue
    }
    if (parenDepth > 0) {
      continue
    }
    const next = input[i + 1]
    if (ch === '&' && next === '&') {
      pushSegment(i)
      connector = '&&'
      i += 1
      start = i + 1
    } else if (ch === '|' && next === '|') {
      pushSegment(i)
      connector = '||'
      i += 1
      start = i + 1
    } else if (ch === ';') {
      pushSegment(i)
      connector = ';'
      start = i + 1
    }
  }
  pushSegment(input.length)
  return segments
}
