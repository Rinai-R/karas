// Each paired computer's one kept record for Home: its device copy read once, each live read folded in,
// and dropped whenever the computer's generation moves (unpaired, revoked, accepted again).
import { replaceEqualDeep } from '@tanstack/react-query'
import {
  keepComputerBots,
  readKeptComputerBots,
  type KeptComputerBots
} from '../../bots/kept-computer-bots'
import {
  keptBotsGeneration,
  keptBotsRevoked,
  keptBotsUsable,
  subscribeKeptBotsFence
} from '../../bots/kept-server-bot-listings'
import type { HomeComputerBots } from './home-bots-query'
import { foldComputerRead } from './home-computer-record'

export type KeptHomeComputer = {
  generation: number
  /** Only 'done' allows writes. Keep live results visible while retrying a locked store. */
  hydration: 'reading' | 'done' | 'unreadable' | 'retrying'
  kept: KeptComputerBots | null
  /** The live read last folded in: folding it again with the same activity changes nothing. */
  folded: HomeComputerBots | null
}

let records: ReadonlyMap<string, KeptHomeComputer> = new Map()
const listeners = new Set<() => void>()

function publish(next: ReadonlyMap<string, KeptHomeComputer>): void {
  records = next
  listeners.forEach((listener) => listener())
}

export function subscribeKeptHomeComputers(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function keptHomeComputers(): ReadonlyMap<string, KeptHomeComputer> {
  return records
}

// A record begun under an older generation goes, with everything it held; the next hydrate starts afresh.
subscribeKeptBotsFence(() => {
  const next = new Map(
    [...records].filter(([id, record]) => record.generation === keptBotsGeneration(id))
  )
  if (next.size !== records.size) {
    publish(next)
  }
})

export async function hydrateKeptHomeComputers(
  hostIds: readonly string[],
  retryUnreadable = false
): Promise<void> {
  const targets = hostIds.filter((id) =>
    retryUnreadable ? records.get(id)?.hydration === 'unreadable' : !records.has(id)
  )
  if (targets.length === 0) {
    return
  }
  const next = new Map(records)
  const reading = new Map<string, number>()
  for (const id of targets) {
    const existing = records.get(id)
    const generation = keptBotsGeneration(id)
    const revoked = keptBotsRevoked(id)
    next.set(id, {
      generation,
      hydration: revoked ? 'done' : existing ? 'retrying' : 'reading',
      kept: revoked ? null : (existing?.kept ?? null),
      folded: revoked ? null : (existing?.folded ?? null)
    })
    if (!revoked) {
      reading.set(id, generation)
    }
  }
  publish(next)
  if (reading.size === 0) {
    return
  }
  const stored = await readKeptComputerBots([...reading.keys()])
  const landed = new Map(records)
  for (const [id, generation] of reading) {
    const record = landed.get(id)
    if (record?.generation !== generation) {
      continue
    }
    const copy = stored[id]
    if (copy === undefined) {
      landed.set(id, { ...record, hydration: 'unreadable' })
      continue
    }
    // A partial read during a locked launch must not erase offline computers on disk.
    if (record.folded && record.kept) {
      const { answers, groupsByKey } = foldComputerRead(id, copy ?? undefined, record.folded)
      const kept = {
        answers,
        groupsByKey,
        lastActivity: { ...copy?.lastActivity, ...record.kept.lastActivity }
      }
      keepComputerBots(id, kept)
      landed.set(id, { ...record, hydration: 'done', kept })
    } else {
      landed.set(id, { ...record, hydration: 'done', kept: copy })
    }
  }
  publish(landed)
}

function sameActivity(a: Readonly<Record<string, number>>, b: Readonly<Record<string, number>>) {
  const keys = Object.keys(a)
  return keys.length === Object.keys(b).length && keys.every((key) => a[key] === b[key])
}

/** Folds a live read into its computer's record once the device copy is in, and keeps it on the device;
 *  with the copy unreadable, only for this launch, so a partial read never replaces it. */
export function foldKeptHomeComputer(
  hostId: string,
  read: HomeComputerBots,
  lastActivity: Readonly<Record<string, number>>
): void {
  const record = records.get(hostId)
  if (!record || record.hydration === 'reading' || !keptBotsUsable(hostId, record.generation)) {
    return
  }
  if (record.folded === read && sameActivity(record.kept?.lastActivity ?? {}, lastActivity)) {
    return
  }
  const folded = foldComputerRead(hostId, record.kept ?? undefined, read)
  const kept = { answers: folded.answers, groupsByKey: folded.groupsByKey, lastActivity }
  // Before the skip below: an equal record whose last device write failed is written again here.
  if (record.hydration === 'done') {
    keepComputerBots(hostId, kept)
  }
  // A read rebuilt with the same answers must not redraw Home: a redraw that rebuilds it again never settles.
  if (record.kept && replaceEqualDeep(record.kept, kept) === record.kept) {
    record.folded = read
    return
  }
  publish(new Map(records).set(hostId, { ...record, kept, folded: read }))
}
