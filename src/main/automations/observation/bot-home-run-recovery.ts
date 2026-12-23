import type { Automation } from '../../../shared/automations/automation-definition'
import type { AutomationRun } from '../../../shared/automations/history/automation-run'
import type { Store } from '../../persistence/loading-store/store'
import type { OrcaRuntimeService } from '../../runtime/orca-runtime'
import type { AutomationService } from '../automation-service'
import { getBotHomeAcceptance, waitForBotHomeAcceptance } from '../../bots/bot-home-inbox'
import {
  botHomeRunEvent,
  botHomeRunTurn,
  watchBotHomeChatAutomation
} from '../../bots/bot-home-automation'
import { runtimeBotRunResults } from '../../bots/bot-run-results'
import { getBotTerminal } from '../../bots/bot-home-terminal'
import { botHomeMailbox } from '../../bots/bot-home-mail'

/** A shared Home terminal may already be running a different turn after restart. */
export async function recoverBotHomeRun(
  runtime: OrcaRuntimeService,
  store: Pick<Store, 'getBots'>,
  service: Pick<AutomationService, 'markDispatchResult'>,
  automation: Automation,
  run: AutomationRun,
  signal: AbortSignal
) {
  const target = automation.bot
  if (!target) {
    return null
  }
  // Legacy Chat runs can also have sessionKind 'terminal'. Only a TUI Home or a
  // later generation that may have switched back to Chat can have an inbox receipt.
  const bot = store.getBots().find((entry) => entry.id === target.botId)
  if (!bot || (bot.surface !== 'tui' && !bot.generation)) {
    return null
  }
  const event = botHomeRunEvent(runtime, target.botId, run)
  if (!event) {
    return null
  }
  if (target.home || bot.shareViewer) {
    throw new Error('The automation Home is no longer available.')
  }
  await waitForBotHomeAcceptance(runtime, event.id, signal)
  const accepted = await getBotHomeAcceptance(runtime, bot.id, event.operationId)
  if (!accepted || accepted.id !== event.id || accepted.source !== 'automation') {
    throw new Error('Missing Bot automation receipt.')
  }
  const terminal = getBotTerminal(runtime, bot)
  if (run.status === 'dispatching') {
    await service.markDispatchResult({
      runId: run.id,
      status: 'dispatched',
      sessionKind: 'terminal',
      terminalPaneKey: terminal?.paneKey ?? null,
      dispatchedAt: accepted.acceptedAt
    })
  }
  const turn = botHomeRunTurn(runtime, event.id, signal)
  if (accepted.incarnation?.startsWith('chat:')) {
    const row = runtime
      .getOrchestrationDb()
      .db.prepare(
        `SELECT chat_fingerprint FROM bot_home_events WHERE id=? AND NOT EXISTS
       (SELECT 1 FROM bot_home_automation_replies WHERE event_id=?)`
      )
      .get(event.id, event.id)
    if (typeof row?.chat_fingerprint === 'string') {
      watchBotHomeChatAutomation(runtime, accepted, {
        sessionId: accepted.incarnation.slice(5),
        clientMessageId: accepted.operationId,
        fingerprint: row.chat_fingerprint
      })
    }
  }
  const ended = await turn
  signal.throwIfAborted()
  if (runtime.showAutomationRun(automation.id, run.id).status !== 'dispatched') {
    throw new Error('The automation was withdrawn.')
  }
  const threadPost =
    target.resultsTo === 'thread' && run.trigger === 'event' ? run.event?.conversation : undefined
  return runtimeBotRunResults(runtime).deliver({
    bot,
    automation,
    run,
    target: {
      runsIn: 'chat',
      resultsTo: target.resultsTo === 'thread' && !threadPost ? 'none' : target.resultsTo,
      ...(threadPost ? { threadPost } : {})
    },
    sessionId: terminal?.handle ?? botHomeMailbox(bot.id),
    ended
  })
}
