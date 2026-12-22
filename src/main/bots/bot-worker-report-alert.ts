import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { WorkerReportReceipt } from '../runtime/orchestration/db/worker-reports/worker-report-store'
import type { BotItemsRemote } from './bot-items-ops'
import { botOwnerNoticeText } from './bot-owner-notice-copy'

// Existing event IDs identify the receive phase. Handling has an independent replay key.
const HANDLING = 'handling:'
export function alertKey(eventId: string, received: boolean) {
  return received ? `${HANDLING}${eventId}` : eventId
}
export function receiptId(key: string) {
  return key.startsWith(HANDLING) ? key.slice(HANDLING.length) : key
}

const ALERTS = {
  failed: 'workerFailed',
  blocked: 'workerBlocked',
  unknown: 'workerUnknown'
} as const

/** A durable Needs you entry, even for a paused bot. No session lookup, outbox write or wake. */
export async function ensureWorkerReportAlert(
  runtime: OrcaRuntimeService,
  botId: string,
  receipt: WorkerReportReceipt,
  itemUid: string | null
): Promise<boolean> {
  const { eventId, kind } = receipt
  if (kind === 'succeeded' || kind === 'cancelled' || receipt.handledAt !== null) {
    return false
  }
  const host = runtime.botItems
  const store = host.store(false)
  const item = itemUid ? await store.get(itemUid) : null
  const bot = runtime.bots.list().find((entry) => entry.id === botId)
  if (!bot || bot.shareViewer) {
    return false
  }
  // A shared bot's ordinary Items can be read by teammates even outside their default list.
  const linked =
    item && !bot.shares?.length && !bot.members.length && !bot.slackMirror && !bot.telegramMirror
      ? { uid: item.uid, expectedVersion: item.version }
      : null
  const key = ALERTS[kind]
  const delivered = await store.putWorkerReportAlert({
    eventId: alertKey(eventId, receipt.receivedAt !== null),
    replaces: receipt.receivedAt !== null ? eventId : undefined,
    botId,
    linked,
    title: botOwnerNoticeText(key, {}),
    question: botOwnerNoticeText(`${key}Question`, {})
  })
  if (!delivered) {
    return false
  }
  const { withdrawn, ...itemChange } = delivered
  host.numbers.saw(itemChange.number)
  host.changed(withdrawn ? [withdrawn, itemChange] : [itemChange])
  return true
}

const PAGE = 64
const cursors = new WeakMap<BotItemsRemote, string>()

/** Rotate through one indexed page per pass, even if the oldest receipts remain pending indefinitely.
 *  An unavailable receipt store must throw before any Item is retired. */
export async function reconcileWorkerReportAlerts(
  runtime: OrcaRuntimeService,
  active: (eventIds: string[]) => Promise<Set<string>>
): Promise<void> {
  const host = runtime.botItems
  const store = await host.existingStore(false)
  if (!store) {
    return
  }
  const ids = await store.openWorkerReportAlerts(cursors.get(store) ?? '', PAGE)
  if (ids.length) {
    const pending = await active(ids)
    for (const id of ids) {
      if (!pending.has(id)) {
        const changed = await store.retireWorkerReportAlert(id)
        if (changed) {
          host.changed([changed])
        }
      }
    }
  }
  cursors.set(store, ids.length === PAGE ? ids[PAGE - 1]! : '')
}
