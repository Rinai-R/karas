import * as z from 'zod'
import type { DeviceStore } from '../device-store/device-store-contract'
import {
  deviceStoreDraftBackend,
  durableDraftRow,
  durableDraftRowKey,
  pageDraftRowBackend,
  type DurableDraftRow
} from '../drafts/durable-draft-rows'
import type { AutomationDraft } from './automation-draft'

// Only the fields the user changed are kept, so a field edited elsewhere since then is not reverted.
export type AutomationDraftEdits = Partial<AutomationDraft>
/** Where a draft is kept: a page uses its shell-bound store; native binds the paired host's store. */
export type AutomationDraftPlace = { key: string; hostId?: string; store?: DeviceStore }

const editsSchema = z
  .object({
    botId: z.string(),
    targetEdited: z.boolean(),
    setupDecisionEdited: z.boolean(),
    name: z.string(),
    prompt: z.string(),
    agentId: z.string().nullable(),
    surface: z.string(),
    setupId: z.string(),
    workspaceId: z.string(),
    workspaceMode: z.enum(['existing', 'new_per_run']),
    rrule: z.string(),
    timezone: z.string(),
    baseBranch: z.string(),
    setupDecision: z.enum(['inherit', 'run', 'skip']),
    setupTrustHash: z.string(),
    reuseSession: z.boolean(),
    extraAgentArgs: z.string(),
    precheckCommand: z.string(),
    precheckTimeout: z.string(),
    grace: z.string()
  } satisfies Record<keyof AutomationDraft, z.ZodType>)
  .partial()

type Slot = {
  edits: AutomationDraftEdits | null
  // A drop before the row was read: the stored copy is what was dropped, so it never comes back.
  dropped: boolean
  // Dropped since the editor opened: that editor's later typing is not saved (its automation may exist now).
  closed: boolean
  // The open editor, told whenever a read (the first or a retried one) brings saved edits.
  onRestore: ((edits: AutomationDraftEdits) => void) | null
  row: DurableDraftRow
}
const slots = new Map<string, Slot>()

export function automationEditorDraftPlace(
  hostId: string,
  store: DeviceStore | undefined,
  executionHost?: string,
  automationId?: string
): AutomationDraftPlace {
  return {
    key: durableDraftRowKey(
      'automation',
      '',
      `${executionHost ?? 'paired'}:${automationId ?? 'new'}`
    ),
    ...(store ? { hostId, store } : {})
  }
}

/** Lays saved edits over the form, except on fields the user has changed since it opened. */
export function laySavedEdits(
  form: AutomationDraft,
  original: AutomationDraft,
  edits: AutomationDraftEdits
): AutomationDraft {
  const before = new Map(Object.entries(original))
  const now = new Map(Object.entries(form))
  const untouched = Object.entries(edits).filter(([key]) => now.get(key) === before.get(key))
  return untouched.length ? { ...form, ...Object.fromEntries(untouched) } : form
}

function slotFor(place: AutomationDraftPlace): Slot {
  const { key, hostId, store } = place
  const slotKey = store ? `${hostId}\n${key}` : key
  let slot = slots.get(slotKey)
  if (!slot) {
    const created: Slot = {
      edits: null,
      dropped: false,
      closed: false,
      onRestore: null,
      row: durableDraftRow(slotKey, {
        backend: () =>
          store && hostId
            ? deviceStoreDraftBackend(
                {
                  available: () => true,
                  read: (table, keys) => store.read(hostId, table, keys),
                  write: (table, ops) => store.write(hostId, table, ops)
                },
                key
              )
            : pageDraftRowBackend(key),
        snapshot: () => created.edits,
        restore: (saved) => {
          const parsed = editsSchema.safeParse(saved)
          if (created.dropped || !parsed.success || Object.keys(parsed.data).length === 0) {
            return
          }
          // Fields typed before the read landed win over the saved copy.
          created.edits = { ...parsed.data, ...created.edits }
          created.onRestore?.(created.edits)
        }
      })
    }
    slot = created
    slots.set(slotKey, slot)
  }
  return slot
}

/** The page's copy: what was read, plus typing kept in memory while the store can't be read. */
export function readAutomationEditorDraft(
  place: AutomationDraftPlace
): AutomationDraftEdits | null {
  return slotFor(place).edits
}

/** Opens the row for an editor: reads it if it hasn't been, and hands saved edits to `onRestore`. */
export function watchAutomationEditorDraft(
  place: AutomationDraftPlace,
  onRestore: (edits: AutomationDraftEdits) => void
): () => void {
  const slot = slotFor(place)
  slot.closed = false
  slot.onRestore = onRestore
  void slot.row.load()
  return () => {
    if (slot.onRestore === onRestore) {
      slot.onRestore = null
    }
  }
}

export function saveAutomationEditorDraft(
  place: AutomationDraftPlace,
  edits: AutomationDraftEdits | null
): void {
  const slot = slotFor(place)
  if (slot.closed) {
    return
  }
  slot.edits = edits
  slot.row.save(edits ? 'deferred' : 'immediate')
}

// Discarded edits, and edits the host now holds, must not come back.
export function discardAutomationEditorDraft(place: AutomationDraftPlace): void {
  const slot = slotFor(place)
  slot.dropped ||= slot.row.state() === 'pending'
  saveAutomationEditorDraft(place, null)
  slot.closed = true
}
