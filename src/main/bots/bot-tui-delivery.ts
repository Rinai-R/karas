import { botInboxInputReady, botInboxPrompt } from './bot-tui-input'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { BotHomeEvent, InboxCaller } from '../runtime/orchestration/db/bot-home/event-types'
import { sendAgentTurn } from '../runtime/orchestration/turn-delivery/send-agent-turn'
import type { BotChatSender } from './bot-chat-delivery'
import { runtimeBotChats } from './bot-chat-session'
import { watchBotHomeChatAutomation } from './bot-home-automation'
import { admitBotHome, isBotHomeSwitching } from './bot-home-guard'
import { inboxStore } from './bot-home-inbox-store'
import { botHomeMailbox, chatClaim } from './bot-home-mail'
import { ensureBotHome } from './bot-home-surface'
import { getBotTerminal } from './bot-home-terminal'
import { deliverWorkerHomeChat } from './bot-worker-report-consumption'

type Terminal = { handle: string; incarnation: string; generation: number }
type Delivery = {
  runtime: OrcaRuntimeService
  event: BotHomeEvent
  signal: AbortSignal
  beforeDelivery: () => boolean
}

function currentBot({ runtime, event, signal, beforeDelivery }: Delivery) {
  const bot = runtime.bots.list().find((entry) => entry.id === event.botId)
  if (
    !bot ||
    bot.paused ||
    bot.shareViewer ||
    !runtime.bots.enabled() ||
    signal.aborted ||
    isBotHomeSwitching(event.botId) ||
    !beforeDelivery()
  ) {
    return null
  }
  return bot
}

function currentTerminal(delivery: Delivery, target: Terminal) {
  const bot = currentBot(delivery)
  const active = bot?.surface === 'tui' && getBotTerminal(delivery.runtime, bot)
  return active &&
    active.handle === target.handle &&
    active.incarnation === target.incarnation &&
    active.generation === target.generation
    ? bot
    : null
}

async function ready(delivery: Delivery, target: Terminal, pasted?: string): Promise<boolean> {
  const { runtime, signal } = delivery
  const { handle } = target
  if (!currentTerminal(delivery, target)) {
    return false
  }
  if (!pasted) {
    // A reused worker may steer mid-turn. A Bot's private inbox must wait for full idle.
    const wait = await runtime
      .waitForTerminal(handle, {
        condition: 'tui-idle',
        timeoutMs: 3500,
        outlivesRenderer: true,
        signal
      })
      .catch((error: unknown) => {
        if (error instanceof Error && error.message === 'timeout') {
          return null
        }
        throw error
      })
    if (!wait?.satisfied || wait.blockedReason || wait.status !== 'running') {
      return false
    }
  }
  const [agent, status, screen] = await Promise.all([
    runtime.identifyLiveTerminalAgent(handle),
    runtime.getTerminalAgentStatus(handle),
    runtime.readTerminal(handle, { screen: true })
  ])
  const bot = currentTerminal(delivery, target)
  return !!bot && botInboxInputReady(bot.agent, agent, status, screen, pasted)
}

async function notify(delivery: Delivery, target: Terminal) {
  const { runtime, event, signal } = delivery
  const { handle } = target
  const expectedBinding = runtime.getTerminalPromptRequestBinding(handle)
  if (
    runtime.getTerminalProcessIncarnation(handle) !== target.incarnation ||
    expectedBinding.ptyId !== runtime.getTerminalPtyIdForHandle(handle)
  ) {
    throw new Error('terminal_handle_stale')
  }
  const body = botInboxPrompt(event.id)
  let pasted = false
  const result = await sendAgentTurn({
    kind: 'terminal',
    runtime,
    handle,
    signal,
    expectedBinding,
    turn: { purpose: 'external-message', operationId: event.operationId, body },
    withholdSubmitOnDialog: true,
    beforeWrite: async () => {
      if (
        !(await inboxStore(runtime, { kind: 'writing', id: event.id, attempt: event.attempt })) ||
        !(await ready(delivery, target, pasted ? body : undefined))
      ) {
        throw new Error('bot_home_not_writable')
      }
      pasted = true
    }
  })
  const submit = result.prompt?.submit
  if (!result.accepted || (submit && 'withheldFor' in submit)) {
    throw new Error('bot_home_submit_unconfirmed')
  }
  await inboxStore(runtime, {
    kind: 'written',
    id: event.id,
    attempt: event.attempt,
    delayMs: Math.min(300_000, 30_000 * 2 ** event.failures)
  })
}

/** Another agent's mail stays that agent's: its turn is held to the request and settles it. */
function backlogSender({ runtime, event }: Delivery): BotChatSender | undefined {
  if (event.source === 'setup') {
    return 'bot-created'
  }
  const message =
    event.source === 'mail' || event.source === 'topic'
      ? runtime.getOrchestrationDb().getMessageById(event.messageId)
      : undefined
  return (
    message && {
      kind: 'agent',
      senders: [],
      orchestration: {
        message: 'mail-notice',
        mailbox: botHomeMailbox(event.botId),
        dispatchId: null,
        messages: [{ messageId: message.id, runId: message.run_id, from: message.from_handle }]
      }
    }
  )
}

async function sendChatBacklog(delivery: Delivery, sessionId: string, caller: InboxCaller) {
  const { runtime, event } = delivery
  const allowed = () => {
    const bot = currentBot(delivery)
    return (
      !!bot && (bot.surface ?? 'chat') === 'chat' && (bot.generation ?? 0) === caller.generation
    )
  }
  if (!allowed()) {
    throw new Error('bot_home_changed')
  }
  let acceptedAt: number | null = null
  let chatFingerprint: string | undefined
  if (event.source === 'worker') {
    acceptedAt = await deliverWorkerHomeChat(runtime, sessionId, event, allowed)
  } else {
    const { outcome, fingerprint } = await runtimeBotChats(runtime).sendToSession(
      event.botId,
      sessionId,
      event.body,
      { messageId: event.operationId, beforeDelivery: allowed },
      backlogSender(delivery)
    )
    if (
      outcome.kind === 'sent' &&
      outcome.submission?.dispatchState === 'accepted' &&
      !outcome.submission.notAnswered
    ) {
      acceptedAt = outcome.submission.resolvedAt ?? Date.now()
      chatFingerprint = fingerprint
    }
  }
  if (acceptedAt === null) {
    throw new Error('bot_home_chat_acceptance_pending')
  }
  const saved = await inboxStore(runtime, {
    kind: 'ack',
    caller,
    id: event.id,
    attempt: event.attempt,
    acceptedAt,
    chatFingerprint
  })
  if (event.source === 'automation' && saved !== null && chatFingerprint) {
    watchBotHomeChatAutomation(
      runtime,
      { ...event, acceptedAt: saved },
      {
        sessionId,
        clientMessageId: event.operationId,
        fingerprint: chatFingerprint
      }
    )
  }
}

/** A claim is short. The worker compares its attempt again for every transition after async I/O. */
export async function deliverBotHomeEvent(delivery: Delivery) {
  const { runtime, event } = delivery
  if (!currentBot(delivery)) {
    return
  }
  const target = await ensureBotHome(runtime, event.botId)
  const caller = {
    botId: event.botId,
    generation: target.generation,
    ...(target.surface === 'tui'
      ? { incarnation: target.incarnation, handle: target.handle }
      : { incarnation: chatClaim(target.sessionId), handle: null })
  }
  await admitBotHome(event.botId, async () => {
    if (target.surface === 'tui' && !(await ready(delivery, target))) {
      return
    }
    const claimed = await inboxStore(runtime, {
      kind: 'claim',
      id: event.id,
      attempt: event.attempt,
      caller
    })
    if (!claimed) {
      return
    }
    const active = { ...delivery, event: claimed }
    try {
      await (target.surface === 'tui'
        ? notify(active, target)
        : sendChatBacklog(active, target.sessionId, caller))
    } catch {
      // A paste may already be visible. A fresh idle check must find the composer empty before retry.
      await inboxStore(runtime, {
        kind: 'retry',
        id: event.id,
        attempt: claimed.attempt,
        delayMs: Math.min(300_000, 5000 * 2 ** claimed.failures)
      })
    }
  })
}
