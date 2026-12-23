import { createHash } from 'node:crypto'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  createProgramToken,
  isProgramCommand,
  type ProgramReport,
  ProgramResumeScanner
} from './protocol'

const PREFIX = '\x1b]7577;'
const ST = '\x1b\\'
const BEL = '\x07'
const TIME = 1_720_000_000
const CWD = resolve('work tree', '目录')
// Keep the fixture's first byte distinct from the trailing text in unrelated output tests.
const TOKEN = `Z${createProgramToken().slice(1)}`
const HEADER = `pid=41:time=${TIME}:`
const CLEAR = `${HEADER}clear=1`

function encode(text: string): string {
  return Buffer.from(text).toString('base64')
}

function report(argv = ['tool'], cwd = CWD): string {
  return `${HEADER}argv=${argv.map(encode).join(',')}:cwd=${encode(cwd)}`
}

function frame(body: string, end = ST, token = TOKEN): string {
  const mac = createHash('sha256').update(`${body}:${token}`).digest('hex')
  return `${PREFIX}${body}:mac=${mac}${end}`
}

function capture() {
  const records: (ProgramReport | null)[] = []
  const scanner = new ProgramResumeScanner(
    TOKEN,
    (record) => records.push(record),
    () => TIME * 1000
  )
  return { records, scanner }
}

describe('isProgramCommand', () => {
  it('checks stored commands before use, including non-string fields', () => {
    expect(isProgramCommand(['tool', '', '--flag'], CWD)).toBe(true)
    expect(isProgramCommand('tool', CWD)).toBe(false)
    expect(isProgramCommand(['tool', null], CWD)).toBe(false)
    expect(isProgramCommand([], CWD)).toBe(false)
    expect(isProgramCommand(['tool'], undefined)).toBe(false)
    expect(isProgramCommand(['../tool'], CWD)).toBe(false)
    expect(isProgramCommand(['tool'], 'sub/dir')).toBe(false)
  })
})

describe('ProgramResumeScanner', () => {
  it('creates an independent 32-byte base64url secret for each PTY', () => {
    const other = createProgramToken()
    expect(/^P7577_[A-Za-z0-9_-]{43}$/.test(other)).toBe(true)
    expect(Buffer.from(other.slice(6), 'base64url').length).toBe(32)
    expect(other === TOKEN).toBe(false)
  })

  it.each([ST, BEL])('strips a report at every split including the terminator %j', (end) => {
    const argv = [resolve('bin dir', 'tool'), '--restore', '', 'ä,中:𠮷', '$(echo foo) && x', '']
    const input = `before${frame(report(argv), end)}after`
    for (let split = 0; split <= input.length; split++) {
      const { scanner, records } = capture()
      expect(scanner.feed(input.slice(0, split)) + scanner.feed(input.slice(split))).toBe(
        'beforeafter'
      )
      expect(records).toEqual([{ pid: 41, time: TIME, argv, cwd: CWD }])
    }
  })

  it('redacts literal token echoes across any split, even around stripped frames', () => {
    for (let split = 0; split <= TOKEN.length; split++) {
      const { scanner } = capture()
      const left = scanner.feed(`before${TOKEN.slice(0, split)}`)
      const right = scanner.feed(`${TOKEN.slice(split)} ${TOKEN}after`)
      expect(
        left + right ===
          `before${TOKEN.slice(0, split === TOKEN.length ? 0 : Math.min(split, 6))}[redacted] [redacted]after`
      ).toBe(true)
    }
    const { scanner } = capture()
    const echo = `${TOKEN.slice(0, 10)}${frame(CLEAR)}${TOKEN.slice(10)}`
    expect(
      [...echo].map((char) => scanner.feed(char)).join('') === `${TOKEN.slice(0, 6)}[redacted]`
    ).toBe(true)
    expect(scanner.feed(TOKEN) === '[redacted]').toBe(true)
  })

  it('releases a partial token match unchanged as soon as it diverges', () => {
    const { scanner } = capture()
    const part = TOKEN.slice(0, -1)
    expect(scanner.feed(`prompt ${part}`) === `prompt ${part.slice(0, 6)}`).toBe(true)
    expect(scanner.feed(`!${TOKEN}\r\n`) === `${part.slice(6)}![redacted]\r\n`).toBe(true)
  })

  it('passes ordinary data and unrelated escapes unchanged, including split partial matches', () => {
    const { scanner, records } = capture()
    const text = `plain\x1b[0m\x1b]0;title${BEL}\x1b]2;title${ST}\x1b]7;file:///tmp${BEL}\x1b]8;;url${ST}link\x1b]8;;${ST}\x1b]75770;other${ST}\x1b]757;${BEL}`
    const input = `${text}${frame(report())}${frame(CLEAR, BEL)}${text}`
    expect([...input].map((char) => scanner.feed(char)).join('')).toBe(text + text)
    expect(records).toEqual([{ pid: 41, time: TIME, argv: ['tool'], cwd: CWD }, null])
  })

  it('does not authenticate truncated or cancelled frames or consume following escapes', () => {
    const { scanner, records } = capture()
    expect(scanner.feed(`start${frame(CLEAR, '')}`)).toBe('start')
    expect(records).toEqual([])
    expect(scanner.feed(`\x1b]2;title${BEL}${frame(CLEAR, '\x18')}${frame(CLEAR, '\x1a')}`)).toBe(
      `\x1b]2;title${BEL}`
    )
    expect(scanner.feed(`${PREFIX}broken${frame(report())}end`)).toBe('end')
    expect(records).toEqual([{ pid: 41, time: TIME, argv: ['tool'], cwd: CWD }])
  })

  it('counts framing in the 4096-byte cap and drains oversized frames across reads', () => {
    const { scanner, records } = capture()
    const argv = ['tool', 'a'.repeat(2979)]
    const exact = frame(report(argv, '/'))
    expect(Buffer.byteLength(exact)).toBe(4096)
    expect(scanner.feed(exact.slice(0, -1))).toBe('')
    expect(scanner.feed(exact.slice(-1))).toBe('')
    const longer = report([...argv, ''], '/')
    expect(scanner.feed(frame(longer) + frame(longer, BEL))).toBe('')
    expect(scanner.feed(`left${PREFIX}${'a'.repeat(100_000)}`)).toBe('left')
    expect(scanner.feed(`tail${ST}${frame(CLEAR)}right`)).toBe('right')
    expect(records).toEqual([
      { pid: 41, time: TIME, argv, cwd: '/' },
      { pid: 41, time: TIME, argv: [...argv, ''], cwd: '/' },
      null
    ])
  })

  it('requires a matching lowercase SHA-256 suffix on reports and clears', () => {
    const { scanner, records } = capture()
    const signed = frame(CLEAR, '')
    const invalid = [
      frame(report(), ST, createProgramToken()),
      frame(report()).replace('pid=41', 'pid=42'),
      frame(CLEAR, BEL, createProgramToken()),
      signed.replace(/:mac=(.+)$/, (_, hex: string) => `:mac=${hex.toUpperCase()}`) + ST,
      signed.slice(0, -1) + ST,
      `${signed}0${BEL}`,
      `${signed}\n${ST}`,
      `${PREFIX}${CLEAR}${BEL}`
    ]
    expect(scanner.feed(invalid.join('x'))).toBe('x'.repeat(invalid.length - 1))
    expect(records).toEqual([])
  })

  it('rejects malformed fields, noncanonical base64 and invalid UTF-8 even when signed', () => {
    const { scanner, records } = capture()
    const invalid = [
      ...['0', '-1', '1.2', '1e2', '9007199254740992'].map(
        (pid) => `pid=${pid}:time=${TIME}:clear=1`
      ),
      ...['0', '-1', '1.2', '1e2', '9007199254740992', TIME - 301, TIME + 301].map(
        (time) => `pid=41:time=${time}:clear=1`
      ),
      `${HEADER}clear=0`,
      `${HEADER}clear=1:clear=1`,
      `${report()}:clear=1`,
      `${report()}:cwd=${encode(CWD)}`,
      `${HEADER}cwd=${encode(CWD)}:argv=${encode('tool')}`,
      ...['/w==', 'eA=', 'eB==', 'eA== ', 'eA==x', '_w==', 'A'].map(
        (arg) => `${HEADER}argv=${encode('tool')},${arg}:cwd=${encode(CWD)}`
      ),
      `${HEADER}argv=${encode('tool')}:cwd=Ly//`
    ]
    expect(scanner.feed(invalid.map((body) => frame(body)).join(''))).toBe('')
    expect(records).toEqual([])
  })

  it('rejects unsafe executables, relative directories, controls and secret-bearing records', () => {
    const { scanner, records } = capture()
    const invalid = [
      ...['', '.', '..', '-flag', './tool', 'bin/tool', 'bin\\tool', 'C:tool'].map((arg) =>
        report([arg])
      ),
      report([]),
      report(['tool'], 'sub/dir'),
      report(['tool'], ''),
      report(['tool', `secret=${TOKEN}`]),
      report(['tool'], resolve(TOKEN))
    ]
    for (const control of ['\0', '\t', '\n', '\x1f', '\x7f', '\x80', '\x9b', '\x9f']) {
      invalid.push(
        report([`tool${control}`]),
        report(['tool', control]),
        report(['tool'], CWD + control)
      )
    }
    expect(scanner.feed(invalid.map((body) => frame(body)).join('')) === '').toBe(true)
    expect(records.length).toBe(0)
  })

  it('accepts at most 64 arguments and preserves empty arguments', () => {
    const { scanner, records } = capture()
    const argv = ['tool', ...Array<string>(63).fill('')]
    scanner.feed(frame(report([...argv, ''])) + frame(report(argv)))
    expect(records).toEqual([{ pid: 41, time: TIME, argv, cwd: CWD }])
  })

  it('allows modest clock skew and same-second clear, retaining the high-water mark after clear', () => {
    const { scanner, records } = capture()
    scanner.feed(frame(report().replace(String(TIME), String(TIME - 30))))
    scanner.feed(frame(report(['-bad']).replace(String(TIME), String(TIME + 60))))
    scanner.feed(frame(report()))
    scanner.feed(frame(CLEAR.replace(String(TIME), String(TIME - 1))))
    scanner.feed(frame(CLEAR))
    scanner.feed(frame(report().replace(String(TIME), String(TIME - 1))))
    scanner.feed(frame(report().replace(String(TIME), String(TIME + 30))))
    expect(records.map((record) => record?.time ?? null)).toEqual([
      TIME - 30,
      TIME,
      null,
      TIME + 30
    ])
  })
})
it('echoes ordinary typing immediately and preserves the final suffix', () => {
  const scanner = new ProgramResumeScanner('x'.repeat(43), () => {})
  expect(['x', 'a', 'suffix'].map((text) => scanner.feed(text))).toEqual(['x', 'a', 'suffix'])
})

it('drains an unfinished escape but never writes a long partial secret at exit', () => {
  const { scanner } = capture()
  expect(scanner.feed('end\x1b]75') + scanner.drain()).toBe('end\x1b]75')
  expect((scanner.feed(TOKEN.slice(0, -1)) + scanner.drain()).includes(TOKEN.slice(0, -1))).toBe(
    false
  )
  expect(scanner.drain()).toBe('')
})
