import { isHeldAgentPromptDraft } from '../../shared/agent-launch/startup/agent-prompt-injection'
import type { TerminalAgent } from '../../shared/agent-status/identity/terminal-agent'
import type { Bot } from '../../shared/bot-types'
import type {
  RuntimeTerminalAgentStatus,
  RuntimeTerminalRead
} from '../../shared/terminal/runtime/runtime-terminal-contracts'

/** Nothing from a source message, even its operation id, can become terminal input. */
export function botInboxPrompt(id: string) {
  if (!/^[0-9a-f-]{36}$/.test(id)) {
    throw new Error('bot_inbox_invalid_id')
  }
  return `Run karas bot inbox read ${id} and acknowledge its receipt before acting.`
}

/** After paste, the only draft we may submit is the exact notice that we just wrote. */
export function botInboxInputReady(
  expected: Bot['agent'],
  foreground: TerminalAgent | null,
  status: Pick<RuntimeTerminalAgentStatus, 'isRunningAgent' | 'status'>,
  screen: Pick<RuntimeTerminalRead, 'status' | 'source' | 'draft'>,
  pasted?: string
) {
  return (
    foreground === expected &&
    status.isRunningAgent &&
    status.status === 'idle' &&
    screen.status === 'running' &&
    screen.source === 'screen' &&
    (pasted ? isHeldAgentPromptDraft(screen.draft, pasted, 0) : !screen.draft)
  )
}
