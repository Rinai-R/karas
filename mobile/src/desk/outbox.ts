import { randomUUID } from 'expo-crypto'
import { useSyncExternalStore } from 'react'
import { keep, load } from '../disk'
import { tr } from '../i18n'
import { draftOf, setDraft } from '../settings'
import { Lost, type Computer } from './computer'
import type { Picked } from './files'
import { notesOf, sendMarks, settleMarks, type Mark, type Noted } from './markup'
import type { Queue } from './types'

/** A file that goes with a message, with its path once the computer has it. */
export type Carried = Picked & { path?: string }

/** A message the computer hasn't taken yet, as far as the phone knows. From then on it is in the
 * queue there, and goes whether or not the phone is connected. */
export type Leaving = {
  /** The computer takes no second one with it, so it can be sent until there is an answer. */
  id: string
  computer: string
  session: string
  text: string
  files: Carried[]
  /** `waiting` and `unsure` are only for a computer without a queue: there it goes once the session
   * is free, unless the connection ends before. `left`: the app was closed meanwhile. */
  state: 'going' | 'waiting' | 'taken' | 'left' | 'unsure'
  /** Such a computer was given it. */
  given?: boolean
  /** It is made of the marks kept under this name, which are there again if it isn't taken. */
  marks?: string
  /** What `text` says, for a computer that shows it as a card. */
  notes?: Noted[]
}

type Refused = (message: Leaving, error: unknown) => void

const FILE = 'outbox'
/** How long one that was taken is still shown if the queue isn't told. */
const TAKEN_FOR = 5000

const isLost = ({ given, state }: Leaving): boolean => !!given || state === 'unsure'

let list: Leaving[] = (load<Leaving[]>(FILE) ?? [])
  .filter((message) => message.state !== 'taken')
  .map((message) => ({ ...message, state: isLost(message) ? 'unsure' : 'left' }))
const listeners = new Set<() => void>()
const running = new Set<string>()
const pages = new Map<string, Refused>()

const keyOf = (computer: string, session: string): string => `${computer}/${session}`

function set(next: Leaving[]): void {
  list = next
  keep(FILE, list)
  listeners.forEach((listen) => listen())
}

const change = (id: string, to: Partial<Leaving>): void =>
  set(list.map((message) => (message.id === id ? { ...message, ...to } : message)))

export function forgetMessage(id: string): void {
  const marks = find(id)?.marks
  if (marks) {
    settleMarks(marks, id, true)
  }
  set(list.filter((message) => message.id !== id))
}

const find = (id: string): Leaving | undefined => list.find((message) => message.id === id)

/** Puts a message that wasn't taken where it was written. */
function giveBack(message: Leaving, error: unknown): void {
  const key = keyOf(message.computer, message.session)
  const page = pages.get(key)
  if (message.marks) {
    settleMarks(message.marks, message.id, false)
  }
  if (page) {
    page(message, error)
  } else if (!message.marks) {
    setDraft(key, [message.text, draftOf(key)].filter(Boolean).join('\n'))
  }
}

async function run(computer: Computer, id: string): Promise<void> {
  if (running.has(id)) {
    return
  }
  running.add(id)
  try {
    const paths: string[] = []
    for (const file of find(id)?.files ?? []) {
      const path = file.path ?? (await computer.put(find(id)!.session, file))
      paths.push(path)
      const files = find(id)?.files.map((f) => (f.uri === file.uri ? { ...f, path } : f))
      if (!files) {
        return
      }
      change(id, { files })
    }
    const message = find(id)
    if (!message) {
      return
    }
    const { session, text, notes } = message
    // The language is for what lists show of the notes.
    const what = { session, text, files: paths, ...(notes && { notes, lang: tr('en', 'zh') }) }
    if (computer.queues) {
      await computer.ask('send', { ...what, id })
      change(id, { state: 'taken' })
      setTimeout(() => forgetMessage(id), TAKEN_FOR)
      return
    }
    change(id, { given: true })
    await computer.ask<{ waiting?: boolean }>('send', what, (told) => {
      if (told.waiting) {
        change(id, { state: 'waiting' })
      }
    })
    forgetMessage(id)
  } catch (error) {
    const message = find(id)
    if (message && !(error instanceof Lost)) {
      set(list.filter((other) => other !== message))
      giveBack(message, error)
    } else if (message?.given) {
      change(id, { state: 'unsure' })
    }
    // Any other goes again once the computer is connected.
  } finally {
    running.delete(id)
  }
}

/** `made` are the marks it was made of, and the name they are kept under. */
export function sendMessage(
  computer: Computer,
  session: string,
  text: string,
  files: Picked[],
  made?: { key: string; marks: Mark[] }
): void {
  const id = `p-${randomUUID()}`
  const notes = made && notesOf(made.marks)
  set([...list, { id, computer: computer.id, session, text, files, state: 'going', marks: made?.key, notes }])
  if (made) {
    sendMarks(made.key, id, made.marks)
  }
  void run(computer, id)
}

/** Sends one again that was left, or that may have been lost. */
export function sendAgain(computer: Computer, id: string): void {
  change(id, { state: 'going', given: false })
  void run(computer, id)
}

/** The computer is connected, so what couldn't get there goes now. */
export function sendRest(computer: Computer): void {
  for (const { id, computer: to, state } of list) {
    if (to === computer.id && state === 'going') {
      void run(computer, id)
    }
  }
}

/** Forgets what the computer has by now. */
export function settle(computer: string, session: string, queue: Queue): void {
  const known = new Set([...queue.done, ...queue.items.map((item) => item.id)])
  list
    .filter((message) => known.has(message.id) && message.computer === computer && message.session === session)
    .forEach(({ id }) => forgetMessage(id))
}

/** Has what wasn't taken come back to the page of this conversation while it is open. */
export function onRefused(computer: string, session: string, refused: Refused): () => void {
  const key = keyOf(computer, session)
  pages.set(key, refused)
  return () => {
    if (pages.get(key) === refused) {
      pages.delete(key)
    }
  }
}

/** The files that still have to get to a computer. */
export const filesLeaving = (): string[] => list.flatMap(({ files }) => files.map(({ uri }) => uri))

const listen = (on: () => void): (() => void) => {
  listeners.add(on)
  return () => listeners.delete(on)
}

export function leaving(computer: string, session: string): Leaving[] {
  return list.filter((message) => message.computer === computer && message.session === session)
}

export function useLeaving(computer: string, session: string): Leaving[] {
  useSyncExternalStore(listen, () => list)
  return leaving(computer, session)
}
