import { isUtf8 } from 'node:buffer'
import { createHash, randomBytes, timingSafeEqual } from 'node:crypto'
import { isAbsolute } from 'node:path'
import { ownRetainedString } from '../../../shared/text/own-retained-string'

const PREFIX = '\x1b]7577;'
// Only the public marker may cross a read boundary before redaction.
const MARKER = 'P7577_'
const ECHO_LIMIT = MARKER.length
const MAX_FRAME_BYTES = 4096
const MAX_CLOCK_SKEW_SECONDS = 300
// oxlint-disable-next-line no-control-regex -- BEL, CAN, SUB, ESC and C1 ST end or abort an OSC.
const FRAME_END = /[\x07\x18\x1a\x1b\x9c]/g
// oxlint-disable-next-line no-control-regex -- C0, DEL and C1 are forbidden in decoded fields.
const CONTROL = /[\x00-\x1f\x7f-\x9f]/
const MESSAGE =
  /^(pid=([1-9]\d*):time=([1-9]\d*):(?:clear=1|argv=([A-Za-z0-9+/=,]+):cwd=([A-Za-z0-9+/=]+))):mac=([a-f0-9]{64})$/

export type ProgramReport = { pid: number; time: number; argv: string[]; cwd: string }

export function createProgramToken(): string {
  return MARKER + randomBytes(32).toString('base64url')
}

/** Apply the same command constraints to signed reports and records loaded from disk. */
export function isProgramCommand(argv: unknown, cwd: unknown): boolean {
  if (typeof cwd !== 'string' || !isAbsolute(cwd) || CONTROL.test(cwd)) {
    return false
  }
  if (!Array.isArray(argv) || argv.length < 1 || argv.length > 64) {
    return false
  }
  for (const arg of argv) {
    if (typeof arg !== 'string' || CONTROL.test(arg)) {
      return false
    }
  }
  const command: string = argv[0]
  return (
    isAbsolute(command) ||
    (command.trim() !== '' &&
      command !== '.' &&
      command !== '..' &&
      !command.startsWith('-') &&
      !/[/\\]|^[A-Za-z]:/.test(command))
  )
}

function decode(encoded: string): string | null {
  const bytes = Buffer.from(encoded, 'base64')
  // Buffer's decoder also accepts omitted padding, unused nonzero bits and trailing junk.
  return bytes.toString('base64') === encoded && isUtf8(bytes) ? bytes.toString('utf8') : null
}

/** One scanner per PTY. Only a possible introducer or ST and a bounded payload survive a read. */
export class ProgramResumeScanner {
  readonly #token: string
  private readonly onRecord: (record: ProgramReport | null) => void
  private readonly now: () => number
  private readonly reports = new Set<string>()
  private lastTime = 0
  private pending = ''
  private tokenPrefixLength = 0
  // undefined outside a frame, null while draining a rejected frame through its terminator.
  #payload: string | null | undefined

  checkpoint() {
    return {
      reports: [...this.reports],
      lastTime: this.lastTime,
      pending: this.pending,
      payload: this.#payload,
      tokenPrefixLength: this.tokenPrefixLength
    }
  }

  constructor(
    token: string,
    onRecord: (record: ProgramReport | null) => void,
    now = Date.now,
    checkpoint?: ReturnType<ProgramResumeScanner['checkpoint']>
  ) {
    if (checkpoint) {
      for (const mac of checkpoint.reports ?? []) {
        this.reports.add(mac)
      }
      this.lastTime = checkpoint.lastTime
      this.pending = checkpoint.pending
      this.#payload = checkpoint.payload
      this.tokenPrefixLength = checkpoint.tokenPrefixLength
    }
    this.#token = token
    this.onRecord = onRecord
    this.now = now
  }

  feed(data: string): string {
    // Strip first so a removed frame cannot join two fragments into a visible token.
    let output =
      this.#payload === undefined && !this.pending && !data.includes('\x1b')
        ? data
        : this.stripFrames(data)
    if (!output) {
      return ''
    }
    const displayed = Math.min(ECHO_LIMIT, this.tokenPrefixLength)
    if (this.tokenPrefixLength) {
      output = this.#token.slice(0, this.tokenPrefixLength) + output
      this.tokenPrefixLength = 0
    }
    if (output.includes(this.#token)) {
      if (displayed && output.startsWith(this.#token)) {
        output = `${output.slice(0, displayed)}[redacted]${output.slice(this.#token.length)}`
      }
      output = output.replaceAll(this.#token, '[redacted]')
    }
    // Only a suffix shorter than the token can still become an echo on the next read.
    const first = this.#token[0]
    let start = output.indexOf(first, output.length - this.#token.length + 1)
    while (start !== -1) {
      if (this.#token.startsWith(output.slice(start))) {
        this.tokenPrefixLength = output.length - start
        return output.slice(displayed, start + ECHO_LIMIT)
      }
      start = output.indexOf(first, start + 1)
    }
    return output.slice(displayed)
  }

  drain(): string {
    const tail = this.tokenPrefixLength > ECHO_LIMIT ? '[redacted]' : ''
    this.tokenPrefixLength = 0
    const escape = this.#payload === undefined ? this.pending : ''
    this.pending = ''
    this.#payload = undefined
    return tail + escape
  }

  private stripFrames(data: string): string {
    if (this.pending) {
      data = this.pending + data
      this.pending = ''
    }
    let output = ''
    let cursor = 0
    while (cursor < data.length) {
      if (this.#payload === undefined) {
        const start = data.indexOf(PREFIX, cursor)
        if (start === -1) {
          const tail = data.slice(Math.max(cursor, data.length - PREFIX.length + 1))
          const esc = tail.lastIndexOf('\x1b')
          if (esc !== -1 && PREFIX.startsWith(tail.slice(esc))) {
            this.pending = tail.slice(esc)
          }
          return output + data.slice(cursor, data.length - this.pending.length)
        }
        output += data.slice(cursor, start)
        cursor = start + PREFIX.length
        this.#payload = ''
      }

      FRAME_END.lastIndex = cursor
      const end = FRAME_END.exec(data)?.index ?? data.length
      const escape = data[end] === '\x1b'
      const st = escape && data[end + 1] === '\\'
      const partial = end === data.length || (escape && end + 1 === data.length)
      const limit = MAX_FRAME_BYTES - PREFIX.length - (st ? 2 : 1)
      if (this.#payload !== null) {
        const length = end - cursor
        // The wire grammar is ASCII. Reject non-ASCII fragments before retaining them.
        const part = length <= limit - this.#payload.length ? data.slice(cursor, end) : null
        if (part === null || Buffer.byteLength(part) !== length) {
          this.#payload = null
        } else {
          this.#payload += partial ? ownRetainedString(part) : part
        }
      }
      if (partial) {
        this.pending = escape ? '\x1b' : ''
        break
      }
      const payload = this.#payload
      this.#payload = undefined
      // An ESC other than ST begins a new sequence and must reach the next scan intact.
      cursor = end + (st ? 2 : escape ? 0 : 1)
      if (payload !== null && (st || data[end] === '\x07')) {
        this.accept(payload)
      }
    }
    return output
  }

  private accept(payload: string): void {
    const match = MESSAGE.exec(payload)
    if (!match) {
      return
    }
    const [, body, pidText, timeText, args, directory, mac] = match
    const pid = Number(pidText)
    const time = Number(timeText)
    if (
      !Number.isSafeInteger(pid) ||
      !Number.isSafeInteger(time) ||
      time < this.lastTime ||
      Math.abs(time - Math.floor(this.now() / 1000)) > MAX_CLOCK_SKEW_SECONDS
    ) {
      return
    }
    const expected = createHash('sha256').update(body).update(':').update(this.#token).digest()
    if (!timingSafeEqual(expected, Buffer.from(mac, 'hex'))) {
      return
    }
    let record: ProgramReport | null = null
    if (args !== undefined) {
      const cwd = decode(directory)
      if (cwd === null || cwd.includes(this.#token)) {
        return
      }
      const encoded = args.split(',', 65)
      if (encoded.length > 64) {
        return
      }
      const argv: string[] = []
      for (const field of encoded) {
        const arg = decode(field)
        if (arg === null || arg.includes(this.#token)) {
          return
        }
        argv.push(arg)
      }
      if (!isProgramCommand(argv, cwd)) {
        return
      }
      record = { pid, time, argv, cwd }
    }
    if (time > this.lastTime) {
      this.reports.clear()
    }
    // Clears remain valid even when the per-second report budget is exhausted.
    if (record) {
      if (this.reports.has(mac) || this.reports.size >= 256) {
        return
      }
      this.reports.add(mac)
    }
    this.lastTime = time
    this.onRecord(record)
  }
}
