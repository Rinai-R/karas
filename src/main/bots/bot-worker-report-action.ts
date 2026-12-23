import { alertKey } from './bot-worker-report-alert'
import type { BotItemsRemote } from './bot-items-ops'
import type { BotItemEventRecord } from './bot-items-schema'
import type { WorkerReportReceipt } from '../runtime/orchestration/db/worker-reports/worker-report-store'

function intentional(event: BotItemEventRecord) {
  const { to, note } = event.data
  return (
    event.kind === 'status' &&
    (to === 'done' ||
      to === 'canceled' ||
      (to === 'waiting' && typeof note === 'string' && note.trim().length > 0) ||
      (to === 'needs_you' && event.actor.kind === 'bot'))
  )
}

// Exclude prose, automatic moves to working, teammate actions and the alert's own writes.
export async function reportItemDecision(
  store: BotItemsRemote,
  receipt: WorkerReportReceipt,
  botId: string,
  sessionId: string | null,
  linked: string | null
) {
  const targets = new Map<string, number>()
  const keys = [receipt.eventId]
  if (receipt.receivedAt !== null) {
    keys.push(alertKey(receipt.eventId, true))
  }
  // A decision on either delivery survives retirement and a crash before acknowledgement.
  for (const key of keys) {
    const alert = await store.workerReportAlert(key)
    if (alert?.botId === botId) {
      targets.set(alert.uid, Math.min(targets.get(alert.uid) ?? Infinity, alert.statusEventId))
    }
  }
  if (linked && !targets.has(linked)) {
    targets.set(linked, 0)
  }
  for (const [uid, statusEventId] of targets) {
    const item = await store.get(uid, true)
    if (!item || item.ownerBotId !== botId) {
      continue
    }
    let before = 0
    while (true) {
      const events = await store.eventsBefore(uid, before, 50)
      for (let i = events.length - 1; i >= 0; i--) {
        const event = events[i]
        if (event.createdAt < receipt.observedAt) {
          break
        }
        if (!intentional(event)) {
          continue
        }
        const actor = event.actor
        const ownerDecision = actor.kind === 'owner' && !actor.person && event.id > statusEventId
        const botDecision =
          uid === linked &&
          receipt.receivedAt !== null &&
          event.createdAt >= receipt.receivedAt &&
          actor.kind === 'bot' &&
          actor.botId === botId &&
          sessionId !== null &&
          actor.chatId === sessionId
        if (ownerDecision || botDecision) {
          return { ownerDecision, actionRef: `item:${uid}:${event.id}` }
        }
      }
      if (events.length < 50 || events[0].createdAt < receipt.observedAt) {
        break
      }
      before = events[0].id
    }
  }
  return null
}
