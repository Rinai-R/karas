import type { Bot } from '../../shared/bot-types'
import { actsForOwner } from '../../shared/bots/bot-acts-for'
import {
  formatOrcaSessionAddress,
  isOrcaSessionId,
  type OrcaSessionId
} from '../../shared/agent-session/identity/orca-session-address'
import { folderWorkspaceKey } from '../../shared/workspace/identity/workspace-scope'
import { workspaceConversationKeys } from '../runtime/agent-session/records/agent-session-conversation-key-index'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { resolveOrcaSessionParty } from '../runtime/orchestration/addressing/orchestration-party'
import { createChatOrcaSessionIdResolver } from '../runtime/orchestration/addressing/session-lineage/canonical-orca-session-id'
import {
  listUnreadChatMail,
  moveUnreadChatMail
} from '../runtime/orchestration/db/bot-home/chat-mail'
import { sessionMailTaker } from '../runtime/orchestration/db/messages/mail-taker'
import type { OrchestrationDb } from '../runtime/orchestration/db/orchestration-db'
import type { MessageRow } from '../runtime/orchestration/db/orchestration-records'
import { botItemMailImageBlocks } from '../runtime/orchestration/mailbox/structured-mail/bot-item-mail-images'
import { structuredMailWasDeliveredWhole } from '../runtime/orchestration/mailbox/structured-mail/structured-mail-whole'
import { botRequestRecord } from '../runtime/rpc/methods/orchestration/messaging/bot-request-record'
import { requireStructuredHost } from './bot-chat-session'
import { readBotConversationActsForMany } from './bot-conversation-acts-for'

type Host = Awaited<ReturnType<typeof requireStructuredHost>>

/** The owner's mailboxes among these Chats: each Chat's address, and the Runs it coordinates. */
function ownerMailboxes(
  runtime: OrcaRuntimeService,
  sessionIds: readonly OrcaSessionId[]
): string[] {
  const rootOf = createChatOrcaSessionIdResolver()
  const db = runtime.getOrchestrationDb()
  // A Chat with no record is the owner's own.
  const recorded = readBotConversationActsForMany(runtime, [...new Set(sessionIds.map(rootOf))])
  const owned = sessionIds.filter((id) => {
    const record = recorded.get(rootOf(id))
    return !record || actsForOwner(record.actsFor)
  })
  return [
    ...new Set(
      owned.flatMap((id) => [
        formatOrcaSessionAddress(id),
        ...db
          .runsBoundToCoordinator({ orcaSessionId: id, paneKey: null, terminalHandle: null })
          .map((run) => `run:${run.id}`)
      ])
    )
  ]
}

/** Mail whose card the agent took whole before its Chat closed was read there. */
async function settleTaken(db: OrchestrationDb, host: Host, mail: readonly MessageRow[]) {
  const byId = new Map(mail.map((message) => [message.id, message]))
  for (const row of db.getStructuredMailSendsForMessages([...byId.keys()])) {
    const message = byId.get(row.message_id)
    // An unreadable journal proves nothing was read: the mail moves, and names itself to the reader.
    const observed = await host.mailObservation(row).catch(() => null)
    if (message && observed && structuredMailWasDeliveredWhole(row, message, observed)) {
      db.retireStructuredMailSend(row, { read: true, taker: sessionMailTaker(row.session_id) })
    }
  }
}

/** Moves the owner's unread mail out of Chats that closed into the inbox the Bot's Home reads next,
 *  whichever surface that is. Mail for another person stays: the Home is the owner's alone. */
export async function moveChatMail(
  runtime: OrcaRuntimeService,
  bot: Bot,
  sessionIds: readonly OrcaSessionId[]
): Promise<void> {
  const mailboxes = ownerMailboxes(runtime, sessionIds)
  const db = runtime.getOrchestrationDb()
  const mail = listUnreadChatMail(db, mailboxes).filter(({ id }) => {
    const request = db.getBotRequest(id)
    const record = request && botRequestRecord(db, id)
    return (
      !request ||
      (record?.toBotId === bot.id &&
        !record.group &&
        actsForOwner(record.askers) &&
        db.getBotRequestOutcome(id) === null)
    )
  })
  if (mail.length === 0) {
    return
  }
  await settleTaken(db, await requireStructuredHost(runtime), mail)
  moveUnreadChatMail(
    db,
    bot.id,
    mail.map((message) => ({
      id: message.id,
      images: botItemMailImageBlocks(message).map(({ path }) => path)
    }))
  )
  // The closed Chats may still queue cards for this mail; deleting them keeps a later reopen clean.
  runtime.withdrawStaleChatMail(new Set(mail.map(({ to_handle }) => to_handle)))
}

const takenOver = new WeakMap<OrcaRuntimeService, Map<string, number>>()

/** A Bot now in a terminal reads no Chat. The owner's unread mail moves to its inbox, and what cannot
 *  move goes back to its sender. Runs once per switch and start, and again after a failure. */
export async function takeOverChatMail(runtime: OrcaRuntimeService, bot: Bot): Promise<void> {
  const done = takenOver.get(runtime) ?? new Map<string, number>()
  takenOver.set(runtime, done)
  const generation = bot.generation ?? 0
  if (bot.surface !== 'tui' || done.get(bot.id) === generation) {
    return
  }
  try {
    const { store } = (await requireStructuredHost(runtime)).deps
    const db = runtime.getOrchestrationDb()
    const home = folderWorkspaceKey(bot.folderWorkspaceId)
    // A Worker running in the Bot's folder keeps its own mail.
    const chats = store
      .conversationsKeyedBy(workspaceConversationKeys, home)
      .flatMap(({ sessionId }) =>
        isOrcaSessionId(sessionId) && resolveOrcaSessionParty(sessionId, db).terminalHandle === null
          ? [sessionId]
          : []
      )
    await moveChatMail(runtime, bot, chats)
    // Loaded here: the request outcomes reach bot groups, which open Chats through this module.
    const { dropUnreadBotRequests } =
      await import('../runtime/rpc/methods/orchestration/messaging/bot-request-outcome')
    await dropUnreadBotRequests(runtime, bot.id, 'moved-to-terminal')
    done.set(bot.id, generation)
  } catch {
    // The switch stands. The next open or start moves what is still in the Chats.
    console.warn('[bots] Could not move Chat mail to a terminal Home. The next open retries.')
  }
}
