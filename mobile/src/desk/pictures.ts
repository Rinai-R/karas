import { headOf, keepPicture, keptPicture } from '../disk'
import { Lost, type Computer } from './computer'
import type { Picture } from './types'

/** What there is of a picture: where it is kept, or why it isn't there. */
export type Got = { uri?: string; trouble?: unknown; size?: Size }

export type Size = { width: number; height: number }

/** How many are fetched at once, so that what else is asked for gets its turn. */
const AT_ONCE = 3

type Fetch = { at: string; run: () => Promise<void> }

const got = new Map<string, Got>()
const listeners = new Set<() => void>()
const waiting: Fetch[] = []
const asked = new Set<string>()
let running = 0

export function onPictures(on: () => void): () => void {
  listeners.add(on)
  return () => listeners.delete(on)
}

const nameOf = (picture: Picture, full: boolean): string => `${picture.id}-${full ? 'full' : 'small'}`
const placeOf = (computer: Computer, name: string): string => `${computer.id}/${name}`

export const gotPicture = (computer: Computer, picture: Picture, full = false): Got | undefined =>
  got.get(placeOf(computer, nameOf(picture, full)))

function put(at: string, value: Got | undefined): void {
  if (value) {
    got.set(at, value)
  } else {
    got.delete(at)
  }
  listeners.forEach((listen) => listen())
}

function next(): void {
  while (running < AT_ONCE && waiting.length) {
    // What was scrolled to last is looked at now.
    const { at, run } = waiting.pop()!
    running++
    void run().finally(() => {
      running--
      asked.delete(at)
      next()
    })
  }
}

/** How many pixels a PNG has, which says so right at its beginning. */
export function sizeOfPng(bytes: Uint8Array): Size | undefined {
  if (bytes.length < 24 || String.fromCharCode(...bytes.slice(1, 4)) !== 'PNG') {
    return undefined
  }
  const head = new DataView(bytes.buffer, bytes.byteOffset)
  return { width: head.getUint32(16), height: head.getUint32(20) }
}

async function fetch(computer: Computer, session: string, picture: Picture, full: boolean): Promise<Uint8Array> {
  const pieces: Uint8Array[] = []
  const { sketch } = picture
  const { bytes } = await computer.ask<{ bytes: number }>(
    sketch ? 'draw' : 'picture',
    sketch ? { ...sketch, scale: sketch.scale * (full ? 2 : 1) } : { session, id: picture.id, full },
    undefined,
    [],
    (piece) => pieces.push(piece)
  )
  const whole = new Uint8Array(pieces.reduce((sum, piece) => sum + piece.length, 0))
  let at = 0
  for (const piece of pieces) {
    whole.set(piece, at)
    at += piece.length
  }
  // The connection ended in between.
  if (!whole.length || whole.length !== bytes) {
    throw new Lost()
  }
  return whole
}

/** Gets a picture, unless it is here or on its way. One that failed is only tried again if told. */
export function wantPicture(computer: Computer, session: string, picture: Picture, full = false, again = false): void {
  const name = nameOf(picture, full)
  const at = placeOf(computer, name)
  const had = got.get(at)
  if (had?.uri || asked.has(at) || (had?.trouble && !again)) {
    return
  }
  // It becomes the name of a file.
  if (!/^[0-9a-f]{32}$/.test(picture.id)) {
    return put(at, { trouble: new Error('not a picture') })
  }
  const kept = keptPicture(computer.id, name)
  if (kept) {
    return put(at, { uri: kept, size: picture.sketch && sizeOfPng(headOf(kept, 24)) })
  }
  if (picture.sketch && !computer.draws) {
    return
  }
  asked.add(at)
  if (had) {
    put(at, undefined)
  }
  const run = async (): Promise<void> => {
    try {
      const bytes = await fetch(computer, session, picture, full)
      put(at, { uri: keepPicture(computer.id, name, bytes), size: picture.sketch && sizeOfPng(bytes) })
    } catch (trouble) {
      put(at, { trouble })
    }
  }
  waiting.push({ at, run })
  next()
}

/** Whether it only failed for want of a connection, so that it is worth another try with one. */
export const wasLost = (value: Got | undefined): boolean => value?.trouble instanceof Lost

/** What stands in a text for a picture that is shown, as some agents write it. */
export const withoutMarks = (text: string): string =>
  text.replace(/^(?:[ \t]*\[Image #\d+[^\]\n]{0,30}\])+[ \t]*\n?/gm, '').trim()
