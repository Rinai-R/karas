import { createHash, randomUUID } from 'node:crypto'
import { mkdir, open, rename, rm, writeFile } from 'node:fs/promises'
import { dirname, isAbsolute, join } from 'node:path'
import {
  createProgramToken,
  isProgramCommand,
  ProgramResumeScanner,
  type ProgramReport
} from './protocol'

import { isProcessAlive } from '../endpoint/identity/daemon-process-inspection'

type Command = Pick<ProgramReport, 'argv' | 'cwd'>
const pending = new Map<string, Promise<void>>()

async function load(file: string): Promise<Command | null> {
  await pending.get(file)
  try {
    const handle = await open(file, 'r')
    try {
      const info = await handle.stat()
      if (
        !info.isFile() ||
        info.size > 16384 ||
        (process.platform !== 'win32' && info.mode & 0o077)
      ) {
        return null
      }
      const value = JSON.parse(await handle.readFile('utf8'))
      return value?.version === 1 && isProgramCommand(value.argv, value.cwd)
        ? { argv: value.argv, cwd: value.cwd }
        : null
    } finally {
      await handle.close()
    }
  } catch {
    return null
  }
}

function persist(file: string, record: Command | null): void {
  const previous = pending.get(file)
  const write = async (): Promise<void> => {
    await previous
    if (!record) {
      return rm(file, { force: true })
    }
    await mkdir(dirname(file), { recursive: true, mode: 0o700 })
    const temp = `${file}.${randomUUID()}`
    try {
      await writeFile(
        temp,
        JSON.stringify({ version: 1, updatedAt: Date.now(), argv: record.argv, cwd: record.cwd }),
        { flag: 'wx', mode: 0o600, flush: true }
      )
      await rename(temp, file)
    } finally {
      await rm(temp, { force: true })
    }
  }
  const job = write()
    .catch(() => {
      console.warn('[pty] Could not update private program resume state')
    })
    .finally(() => {
      if (pending.get(file) === job) {
        pending.delete(file)
      }
    })
  pending.set(file, job)
}

function programFile(key: string) {
  const root = process.env.KARAS_USER_DATA_PATH
  return root && isAbsolute(root)
    ? join(root, 'program-resume', createHash('sha256').update(key).digest('hex'))
    : null
}

export async function openProgramSession(id: string, env: Record<string, string>) {
  const key = env.KARAS_PANE_KEY ? `pane:${env.KARAS_PANE_KEY}` : `pty:${id}`
  const file = programFile(key)
  const saved = file ? await load(file) : null
  const token = createProgramToken()
  env.OSC7577_TOKEN = token
  return trackProgram(key, token, saved)
}

type Active = (Command & { pid?: number }) | null
export type ProgramHandover = {
  key: string
  token: string
  active: Active
  scanner: ReturnType<ProgramResumeScanner['checkpoint']>
}

export function adoptProgramSession(state: ProgramHandover) {
  if (!/^(?:P7577_)?[A-Za-z0-9_-]{43}$/.test(state.token) || typeof state.key !== 'string') {
    throw new Error('Invalid program handover')
  }
  return trackProgram(state.key, state.token, state.active, state.scanner)
}

function trackProgram(
  key: string,
  token: string,
  saved: Active,
  checkpoint?: ProgramHandover['scanner']
) {
  const file = programFile(key)
  let active: Active = saved
  let closed = false
  let timer: ReturnType<typeof setTimeout> | undefined
  let foreground: (() => Promise<boolean>) | undefined
  function watch(): void {
    if (!active || closed || timer || !foreground) {
      return
    }
    const current = active
    timer = setTimeout(async () => {
      timer = undefined
      // A wrapper can share the foreground process group with its child.
      if (
        current.pid &&
        current.pid > 0 &&
        current.pid <= 0x7fffffff &&
        isProcessAlive(current.pid)
      ) {
        watch()
        return
      }
      if ((await foreground?.().catch(() => false)) && current === active && !closed) {
        update(null)
      }
      watch()
    }, 1500)
    timer.unref()
  }
  function update(record: Command | null): void {
    if (closed || (!record && !active)) {
      return
    }
    active = record
    if (file) {
      persist(file, record)
    }
    if (!record) {
      clearTimeout(timer)
      timer = undefined
    }
    watch()
  }
  const scanner = new ProgramResumeScanner(token, update, Date.now, checkpoint)
  return {
    saved,
    handover: (): ProgramHandover => ({ key, token, active, scanner: scanner.checkpoint() }),
    drain(emit: (tail: string) => void) {
      const tail = scanner.drain()
      if (tail) {
        emit(tail)
      }
    },
    feed: (data: string) => scanner.feed(data),
    observeShell(check: () => Promise<boolean>) {
      foreground = check
      watch()
    },
    shellReturned() {
      update(null)
    },
    finish(retire: boolean) {
      if (retire) {
        update(null)
      }
      closed = true
      clearTimeout(timer)
    }
  }
}
export type ProgramSession = Awaited<ReturnType<typeof openProgramSession>>
