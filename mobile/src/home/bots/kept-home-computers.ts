// Each paired computer's one kept record for Home: its device copy read once, each live read folded in,
// and dropped whenever the computer's generation moves (unpaired, revoked, accepted again).
import { replaceEqualDeep } from '@tanstack/react-query'
import { hostBotsKey } from '../../bots/host-bots-read'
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

// While locked, remember only which disk entries can still fill gaps. A later failed
// inventory must not undo a removal or a change of installation seen on an earlier read.
// Failed reads without an ID leave the installation unknown (undefined). A successful
// legacy listing without an ID can only inherit rooms from another such listing (null).
type Installation = string | null | undefined
type DiskFallback = {
  inventoryKnown: boolean
  installations: Map<string, Installation>
}
type HomeRecord = KeptHomeComputer & { fallback?: DiskFallback }

function canUseDisk(
  fallback: DiskFallback,
  local: string,
  key: string,
  installationId: Installation
): boolean {
  if (!fallback.installations.has(key)) {
    return !fallback.inventoryKnown && key !== local
  }
  const known = fallback.installations.get(key)
  return known === undefined || known === installationId
}

function narrowFallback(
  hostId: string,
  previous: DiskFallback | undefined,
  read: HomeComputerBots
): DiskFallback {
  const local = hostBotsKey(hostId)
  const inventory = hostBotsKey(hostId, 'relay-inventory')
  const missing = read.answers.some(({ key }) => key === inventory)
  const installations = missing ? new Map(previous?.installations) : new Map<string, Installation>()
  for (const { key, installationId, answer } of read.answers) {
    if (key === inventory) {
      continue
    }
    const known =
      installationId ?? (answer.kind === 'bots' ? null : previous?.installations.get(key))
    if (answer.kind === 'no-capability' || (previous && !canUseDisk(previous, local, key, known))) {
      installations.delete(key)
      continue
    }
    installations.set(key, known)
  }
  return { inventoryKnown: !missing || !!previous?.inventoryKnown, installations }
}

function mergeUnlocked(
  id: string,
  copy: KeptComputerBots,
  live: KeptComputerBots,
  fallback: DiskFallback,
  read: HomeComputerBots
): KeptComputerBots {
  // Seed the final fold with every successful answer and its original read time.
  // Only missing answers and rooms may come from the device copy.
  const local = hostBotsKey(id)
  const answers = new Map(live.answers.map((entry) => [entry.key, entry]))
  const groupsByKey = { ...live.groupsByKey }
  for (const saved of copy.answers) {
    const { key, installationId } = saved
    if (!canUseDisk(fallback, local, key, installationId ?? null)) {
      continue
    }
    if (!answers.has(key)) {
      answers.set(key, saved)
    }
    if (copy.groupsByKey[key]) {
      groupsByKey[key] ??= copy.groupsByKey[key]
    }
  }
  const lastActivity = { ...copy.lastActivity, ...live.lastActivity }
  const merged = foldComputerRead(
    id,
    { answers: [...answers.values()], groupsByKey, lastActivity },
    read
  )
  return { answers: merged.answers, groupsByKey: merged.groupsByKey, lastActivity }
}

let records: ReadonlyMap<string, HomeRecord> = new Map()
const listeners = new Set<() => void>()

function publish(next: ReadonlyMap<string, HomeRecord>): void {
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
      folded: revoked ? null : (existing?.folded ?? null),
      fallback: existing?.fallback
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
    const { fallback, kept: live, folded } = record
    let kept = copy
    if (live && folded && fallback) {
      kept = copy ? mergeUnlocked(id, copy, live, fallback, folded) : live
      keepComputerBots(id, kept)
    }
    landed.set(id, { generation, hydration: 'done', kept, folded })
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
  } else if (record.folded !== read) {
    record.fallback = narrowFallback(hostId, record.fallback, read)
  }
  // A read rebuilt with the same answers must not redraw Home: a redraw that rebuilds it again never settles.
  if (record.kept && replaceEqualDeep(record.kept, kept) === record.kept) {
    record.folded = read
    return
  }
  publish(new Map(records).set(hostId, { ...record, kept, folded: read }))
}
