import { createHmac, randomBytes, timingSafeEqual } from 'node:crypto'
import type { BotHomeEvent } from '../runtime/orchestration/db/bot-home/event-types'

// A host restart invalidates outstanding challenges. The new run can read the same event again.
const secret = randomBytes(32)
const PAGE_CHARS = 4096

function proof(event: BotHomeEvent, page: number | 'ack') {
  return createHmac('sha256', secret)
    .update(
      JSON.stringify([
        event.botId,
        event.id,
        event.operationId,
        event.messageId,
        event.digest,
        event.generation,
        event.incarnation,
        event.attempt,
        page
      ])
    )
    .digest('hex')
}

export function validBotHomeReceipt(event: BotHomeEvent, receipt: string) {
  const value = Buffer.from(receipt)
  return value.length === 64 && timingSafeEqual(value, Buffer.from(proof(event, 'ack')))
}

/** A cursor proves the preceding page was returned for this attempt. Only the last page carries a receipt. */
export function botHomePage(event: BotHomeEvent, cursor?: string) {
  const start = cursor === undefined ? 0 : Number(cursor.split('.', 1)[0])
  if (
    cursor !== undefined &&
    (!Number.isSafeInteger(start) ||
      start <= 0 ||
      start >= event.body.length ||
      cursor !== `${start}.${proof(event, start)}`)
  ) {
    return null
  }
  let end = start + PAGE_CHARS
  if (
    end < event.body.length &&
    event.body.charCodeAt(end - 1) >= 0xd800 &&
    event.body.charCodeAt(end - 1) <= 0xdbff
  ) {
    end -= 1
  }
  return {
    id: event.id,
    source: event.source,
    messageId: event.messageId,
    body: event.body.slice(start, end),
    ...(end < event.body.length
      ? { nextCursor: `${end}.${proof(event, end)}` }
      : { receipt: proof(event, 'ack') })
  }
}
