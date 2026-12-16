import { normalizeToolInput } from '../../../../../../shared/native-chat/tools/native-chat-tool-summary'

const LANGUAGE_BY_EXTENSION = new Map<string, string>([
  ['ts', 'typescript'],
  ['mts', 'typescript'],
  ['cts', 'typescript'],
  ['tsx', 'tsx'],
  ['js', 'javascript'],
  ['mjs', 'javascript'],
  ['cjs', 'javascript'],
  ['jsx', 'jsx'],
  ['json', 'json'],
  ['jsonc', 'jsonc'],
  ['md', 'markdown'],
  ['mdx', 'mdx'],
  ['css', 'css'],
  ['scss', 'scss'],
  ['less', 'less'],
  ['html', 'html'],
  ['htm', 'html'],
  ['xml', 'xml'],
  ['svg', 'xml'],
  ['py', 'python'],
  ['go', 'go'],
  ['rs', 'rust'],
  ['sh', 'shellscript'],
  ['bash', 'shellscript'],
  ['zsh', 'shellscript'],
  ['fish', 'fish'],
  ['ps1', 'powershell'],
  ['sql', 'sql'],
  ['yml', 'yaml'],
  ['yaml', 'yaml'],
  ['toml', 'toml'],
  ['swift', 'swift'],
  ['rb', 'ruby'],
  ['java', 'java'],
  ['kt', 'kotlin'],
  ['c', 'c'],
  ['h', 'c'],
  ['cpp', 'cpp'],
  ['cc', 'cpp'],
  ['cxx', 'cpp'],
  ['hpp', 'cpp'],
  ['cs', 'csharp'],
  ['php', 'php'],
  ['vue', 'vue'],
  ['svelte', 'svelte'],
  ['graphql', 'graphql'],
  ['gql', 'graphql'],
  ['diff', 'diff'],
  ['patch', 'diff']
])

const LANGUAGE_BY_BASENAME = new Map<string, string>([
  ['dockerfile', 'dockerfile'],
  ['makefile', 'makefile'],
  ['gnumakefile', 'makefile'],
  ['.bashrc', 'shellscript'],
  ['.zshrc', 'shellscript'],
  ['.gitignore', 'shellscript']
])

export function nativeChatLanguageFromPath(filePath: string | null | undefined): string | null {
  if (!filePath) {
    return null
  }
  const normalized = filePath.trim()
  if (!normalized) {
    return null
  }
  const base = normalized.split(/[\\/]/).at(-1)?.toLowerCase() ?? ''
  if (!base) {
    return null
  }
  const special = LANGUAGE_BY_BASENAME.get(base)
  if (special) {
    return special
  }
  const dot = base.lastIndexOf('.')
  if (dot <= 0 || dot === base.length - 1) {
    return null
  }
  return LANGUAGE_BY_EXTENSION.get(base.slice(dot + 1)) ?? null
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
}

function positiveInteger(value: unknown): number | null {
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0 ? value : null
}

function shortenWorkdir(raw: string): string {
  const trimmed = raw.trim().replace(/[\\/]+$/, '')
  if (!trimmed) {
    return ''
  }
  const homeShort = trimmed.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~')
  if (homeShort.length <= 36) {
    return homeShort
  }
  const segments = homeShort.split(/[\\/]/).filter(Boolean)
  if (segments.length <= 2) {
    return homeShort
  }
  return `…/${segments.slice(-2).join('/')}`
}

export function nativeChatToolWorkdir(input: unknown): string | null {
  const normalized = normalizeToolInput(input)
  if (!isPlainRecord(normalized)) {
    return null
  }
  const candidate = normalized.workdir ?? normalized.cwd
  if (typeof candidate !== 'string' || !candidate.trim()) {
    return null
  }
  const shortened = shortenWorkdir(candidate)
  return shortened || null
}

export function nativeChatToolReadRange(input: unknown): string | null {
  const normalized = normalizeToolInput(input)
  if (!isPlainRecord(normalized)) {
    return null
  }
  const startLine =
    positiveInteger(normalized.start_line) ??
    positiveInteger(normalized.StartLine) ??
    positiveInteger(normalized.offset)
  const endLine = positiveInteger(normalized.end_line) ?? positiveInteger(normalized.EndLine)
  const limit = positiveInteger(normalized.limit)
  if (startLine !== null && endLine !== null && endLine >= startLine) {
    return `L${startLine}-${endLine}`
  }
  if (startLine !== null && limit !== null) {
    return `L${startLine}-${startLine + limit - 1}`
  }
  if (startLine !== null) {
    return `L${startLine}+`
  }
  return null
}

export function nativeChatToolReadStartLine(input: unknown): number {
  const normalized = normalizeToolInput(input)
  if (!isPlainRecord(normalized)) {
    return 1
  }
  return (
    positiveInteger(normalized.start_line) ??
    positiveInteger(normalized.StartLine) ??
    positiveInteger(normalized.offset) ??
    1
  )
}

export type NativeChatNumberedCode = {
  lineNumbers: readonly number[]
  lines: readonly string[]
}

const NUMBERED_READ_LINE = /^\s*(\d+)(?:→|\t)(.*)$/

export function parseReadToolOutput(output: string): NativeChatNumberedCode | null {
  if (!output) {
    return null
  }
  const rawLines = output.replace(/\r\n/g, '\n').split('\n')
  if (rawLines.at(-1) === '') {
    rawLines.pop()
  }
  if (rawLines.length === 0) {
    return null
  }
  let nonEmpty = 0
  let matched = 0
  const lineNumbers: number[] = []
  const lines: string[] = []
  for (const rawLine of rawLines) {
    if (rawLine.length === 0) {
      lineNumbers.push((lineNumbers.at(-1) ?? 0) + 1)
      lines.push('')
      continue
    }
    nonEmpty += 1
    const match = NUMBERED_READ_LINE.exec(rawLine)
    if (match) {
      matched += 1
      lineNumbers.push(Number(match[1]))
      lines.push(match[2] ?? '')
    } else {
      lineNumbers.push((lineNumbers.at(-1) ?? 0) + 1)
      lines.push(rawLine)
    }
  }
  if (nonEmpty === 0 || matched / nonEmpty < 0.8) {
    return null
  }
  return { lineNumbers, lines }
}

export function buildNumberedLines(text: string, startLine = 1): NativeChatNumberedCode {
  const rawLines = text.replace(/\r\n/g, '\n').split('\n')
  if (rawLines.length > 1 && rawLines.at(-1) === '') {
    rawLines.pop()
  }
  const lineNumbers = rawLines.map((_, index) => startLine + index)
  return { lineNumbers, lines: rawLines }
}

export type NativeChatElidedLines =
  | {
      elided: false
      totalLines: number
      lines: readonly string[]
    }
  | {
      elided: true
      totalLines: number
      omittedLines: number
      head: readonly string[]
      tail: readonly string[]
      tailStartIndex: number
    }

export const DEFAULT_ELIDE_THRESHOLD = 24
export const DEFAULT_ELIDE_HEAD = 10
export const DEFAULT_ELIDE_TAIL = 8

export function splitElidedLines(
  lines: readonly string[],
  options?: { threshold?: number; head?: number; tail?: number }
): NativeChatElidedLines {
  const threshold = options?.threshold ?? DEFAULT_ELIDE_THRESHOLD
  const headCount = options?.head ?? DEFAULT_ELIDE_HEAD
  const tailCount = options?.tail ?? DEFAULT_ELIDE_TAIL
  if (lines.length <= threshold || lines.length <= headCount + tailCount + 1) {
    return { elided: false, totalLines: lines.length, lines }
  }
  const tailStartIndex = lines.length - tailCount
  return {
    elided: true,
    totalLines: lines.length,
    omittedLines: tailStartIndex - headCount,
    head: lines.slice(0, headCount),
    tail: lines.slice(tailStartIndex),
    tailStartIndex
  }
}

export function detectOutputLanguage(output: string, filePath?: string | null): string | null {
  const fromPath = nativeChatLanguageFromPath(filePath)
  if (fromPath) {
    return fromPath
  }
  const trimmed = output.trim()
  if (
    trimmed.length >= 2 &&
    trimmed.length <= 12_000 &&
    ((trimmed.startsWith('{') && trimmed.endsWith('}')) ||
      (trimmed.startsWith('[') && trimmed.endsWith(']')))
  ) {
    try {
      JSON.parse(trimmed)
      return 'json'
    } catch {
      return null
    }
  }
  return null
}
