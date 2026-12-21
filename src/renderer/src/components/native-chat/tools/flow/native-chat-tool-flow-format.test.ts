import { describe, expect, it } from 'vitest'
import {
  buildNumberedLines,
  detectOutputLanguage,
  nativeChatLanguageFromPath,
  nativeChatToolReadRange,
  nativeChatToolReadStartLine,
  nativeChatToolWorkdir,
  parseReadToolOutput,
  splitElidedLines
} from './native-chat-tool-flow-format'

describe('nativeChatLanguageFromPath', () => {
  it('maps common extensions and special basenames to highlight grammars', () => {
    expect(nativeChatLanguageFromPath('/repo/src/app.tsx')).toBe('tsx')
    expect(nativeChatLanguageFromPath('server/main.py')).toBe('python')
    expect(nativeChatLanguageFromPath('/repo/Dockerfile')).toBe('dockerfile')
    expect(nativeChatLanguageFromPath('/repo/Makefile')).toBe('makefile')
    expect(nativeChatLanguageFromPath('/repo/README')).toBeNull()
  })
})

describe('nativeChatToolWorkdir', () => {
  it('shortens home paths and deep nested directories', () => {
    expect(nativeChatToolWorkdir({ workdir: '/Users/rinai/project/karas' })).toBe('~/project/karas')
    expect(
      nativeChatToolWorkdir({
        cwd: '/Users/rinai/workspace/very/deep/nested/directory/packages/renderer'
      })
    ).toBe('…/packages/renderer')
    expect(nativeChatToolWorkdir({ command: 'ls' })).toBeNull()
  })
})

describe('read range helpers', () => {
  it('formats explicit line ranges and offset+limit windows', () => {
    expect(nativeChatToolReadRange({ start_line: 18, end_line: 42 })).toBe('L18-42')
    expect(nativeChatToolReadRange({ offset: 10, limit: 25 })).toBe('L10-34')
    expect(nativeChatToolReadRange({ offset: 10 })).toBe('L10+')
    expect(nativeChatToolReadStartLine({ offset: 18 })).toBe(18)
    expect(nativeChatToolReadStartLine({})).toBe(1)
  })
})

describe('parseReadToolOutput', () => {
  it('strips arrow and tab line-number prefixes while preserving exact line numbers', () => {
    const arrowOutput = ['   18→export function run() {', '   19→  return 42', '   20→}'].join('\n')
    expect(parseReadToolOutput(arrowOutput)).toEqual({
      lineNumbers: [18, 19, 20],
      lines: ['export function run() {', '  return 42', '}']
    })

    const tabOutput = ['1\tconst x = 1', '2\tconst y = 2'].join('\n')
    expect(parseReadToolOutput(tabOutput)).toEqual({
      lineNumbers: [1, 2],
      lines: ['const x = 1', 'const y = 2']
    })
  })

  it('returns null for ordinary unnumbered output', () => {
    expect(parseReadToolOutput('PASS src/foo.test.ts\nPASS src/bar.test.ts')).toBeNull()
  })
})

describe('buildNumberedLines and splitElidedLines', () => {
  it('numbers lines from startLine and elides only the middle of long output', () => {
    const lines = Array.from({ length: 30 }, (_, index) => `line ${index + 1}`)
    const numbered = buildNumberedLines(lines.join('\n'), 10)
    expect(numbered.lineNumbers[0]).toBe(10)
    expect(numbered.lineNumbers.at(-1)).toBe(39)

    const elided = splitElidedLines(numbered.lines)
    expect(elided.elided).toBe(true)
    if (elided.elided) {
      expect(elided.head).toHaveLength(10)
      expect(elided.tail).toHaveLength(8)
      expect(elided.omittedLines).toBe(12)
      expect(elided.tailStartIndex).toBe(22)
    }

    expect(splitElidedLines(lines.slice(0, 20)).elided).toBe(false)
  })
})

describe('detectOutputLanguage', () => {
  it('prefers file path language and falls back to valid JSON payloads', () => {
    expect(detectOutputLanguage('plain text', '/repo/foo.ts')).toBe('typescript')
    expect(detectOutputLanguage('{"ok": true, "count": 3}')).toBe('json')
    expect(detectOutputLanguage('not json {')).toBeNull()
  })
})
