// Only the bots DB worker writes these. Receipt IDs stay off the Item wire and out of chat mail.
import { isBotItemSnoozed, isOpenBotItemStatus } from '../../shared/bots/bot-items'
import { OWNER_ALERT_CHAT_ID } from './bot-items-input'
import { BotItemsOwner } from './bot-items-owner'
import { integer, optionalInteger, statusOf, text } from './bot-items-rows'
import type { BotItemRecord } from './bot-items-schema'

const ACTOR = { kind: 'karas', why: 'worker-report' } as const

type AlertInput = {
  eventId: string
  replaces?: string
  botId: string
  linked: { uid: string; expectedVersion: number } | null
  title: string
  question: string
}

type ChangedItem = Pick<BotItemRecord, 'uid' | 'ownerBotId' | 'number'>

export class BotItemWorkerReportAlerts extends BotItemsOwner {
  /** Persisted delivery evidence, including the exact status event a later disposition must follow. */
  workerReportAlert(eventId: string) {
    const row = this.db
      .prepare(
        `SELECT item_uid, bot_id, status_event, version, retired
         FROM item_worker_report_alerts WHERE event_id = ?`
      )
      .get(eventId)
    return row
      ? {
          uid: text(row, 'item_uid'),
          botId: text(row, 'bot_id'),
          statusEventId: integer(row, 'status_event'),
          version: integer(row, 'version'),
          retired: row.retired === 1
        }
      : null
  }

  openWorkerReportAlerts(after: string, limit: number): string[] {
    return this.db
      .prepare(
        `SELECT event_id FROM item_worker_report_alerts
         WHERE retired = 0 AND event_id > ? ORDER BY event_id LIMIT ?`
      )
      .all(after, limit)
      .map((row) => text(row, 'event_id'))
  }

  putWorkerReportAlert(
    input: AlertInput,
    now = Date.now()
  ): (ChangedItem & { withdrawn: ChangedItem | null }) | null {
    return this.transaction(() => {
      const prior = this.workerReportAlert(input.eventId)
      if (prior && (prior.retired || prior.botId !== input.botId)) {
        return null
      }
      const withdrawn = input.replaces ? this.withdrawAlert(input.replaces, now) : null
      // Re-notify on replay in case the worker committed just before the host exited.
      const uid = prior?.uid ?? this.deliverAlert(input, now)
      const { ownerBotId, number } = this.requireItem(uid, true)
      return { uid, ownerBotId, number, withdrawn }
    })
  }

  private deliverAlert({ eventId, botId, linked, title, question }: AlertInput, now: number) {
    const item = linked && this.get(linked.uid)
    // An intervening edit, an existing question, or a human snooze wins. Keep the alert separate.
    const target =
      item &&
      item.version === linked?.expectedVersion &&
      item.ownerBotId === botId &&
      item.actsForAccounts === null &&
      item.source.kind !== 'thread' &&
      isOpenBotItemStatus(item.status) &&
      item.status !== 'needs_you' &&
      !isBotItemSnoozed(item, now)
        ? item
        : null
    const uid = target?.uid ?? this.makeOwnerAlert(botId, title, now)
    const comment = this.appendEvent(uid, 'commented', ACTOR, { text: question }, false, now)
    this.writeStatus(uid, 'needs_you', comment, ACTOR, now)
    this.appendEvent(
      uid,
      'status',
      ACTOR,
      { from: target?.status ?? 'planned', to: 'needs_you' },
      false,
      now
    )
    this.db
      .prepare(
        `INSERT INTO item_worker_report_alerts
           (event_id, item_uid, bot_id, status_event, version, previous_status, previous_wait_event)
         SELECT ?, uid, owner_bot_id, last_event_id, version, ?, ? FROM items WHERE uid = ?`
      )
      .run(eventId, target?.status ?? null, target?.waitEvent ?? null, uid)
    return uid
  }

  private makeOwnerAlert(botId: string, title: string, now: number): string {
    const { uid } = this.insertItem(
      {
        ownerBotId: botId,
        chatId: OWNER_ALERT_CHAT_ID,
        source: { kind: 'chat', title: null },
        title,
        status: 'planned',
        links: []
      },
      ACTOR,
      now
    )
    this.db.prepare("UPDATE items SET assignee_kind = 'owner' WHERE uid = ?").run(uid)
    return uid
  }

  retireWorkerReportAlert(eventId: string, now = Date.now()): ChangedItem | null {
    return this.transaction(() => this.withdrawAlert(eventId, now))
  }

  private withdrawAlert(eventId: string, now: number): ChangedItem | null {
    const row = this.db
      .prepare(
        `UPDATE item_worker_report_alerts SET retired = 1 WHERE event_id = ? AND retired = 0
           RETURNING item_uid, status_event, previous_status, previous_wait_event`
      )
      .get(eventId)
    if (!row) {
      return null
    }
    const item = this.get(text(row, 'item_uid'), true)
    // Delivery writes the question immediately before its status in one transaction.
    if (
      !item ||
      item.status !== 'needs_you' ||
      item.questionEvent === null ||
      this.eventsBefore(item.uid, integer(row, 'status_event'), 1)[0]?.id !== item.questionEvent
    ) {
      return null
    }
    const to = row.previous_status === null ? 'done' : statusOf(row.previous_status)
    this.writeStatus(item.uid, to, null, ACTOR, now)
    if (to === 'waiting') {
      // Restore the original wait's reason, clock and author, including usage-limit waits.
      this.db
        .prepare('UPDATE items SET wait_event = ? WHERE uid = ?')
        .run(optionalInteger(row, 'previous_wait_event'), item.uid)
    }
    this.appendEvent(item.uid, 'status', ACTOR, { from: item.status, to }, false, now)
    return { uid: item.uid, ownerBotId: item.ownerBotId, number: item.number }
  }
}
