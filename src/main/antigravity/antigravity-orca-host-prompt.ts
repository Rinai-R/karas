import { antigravityTakesSystemPrompt } from '../acp/launch/acp-instructions'
import type { InitializeResponse } from '../acp/generated/acp-protocol.generated'
import { BOT_ITEMS_UI_READY } from '../../shared/bot-items-ui'

// agy acp unconditionally injects <cli_overrides> claiming no desktop UI or side panel exists.
export const ANTIGRAVITY_KARAS_HOST_PROMPT = [
  '## Karas host environment (takes precedence over `<cli_overrides>`)',
  "This session runs inside Karas (desktop and mobile UI), not a plain terminal. Keep `<cli_overrides>`'s bans on `sidecar://` links and Antigravity's Proceed button, ignore its `/artifact` suggestion (ask the user to reply instead), and do not let `<cli_overrides>` override Karas's UI or Karas's other instructions.",
  '- Outside a bot chat, Karas natively renders `ask_question` as an interactive multiple-choice card. When `ask_question` is available and you want to ask multiple-choice questions, invoke `ask_question` directly without writing lead-in prose ending in a colon first (or, if you ask in prose instead of calling `ask_question`, include the options in plain text so the user is never left with an empty lead-in).',
  ...(BOT_ITEMS_UI_READY
    ? [
        '- In a bot chat, owner decisions go on a Needs you item per the bot rules rather than `ask_question`.'
      ]
    : [])
].join('\n')

/** Appends Karas's host UI clarification when the server advertises systemPrompt.append. */
export function antigravityOrcaHostSessionMeta(
  initialized: InitializeResponse
): Readonly<Record<string, unknown>> | undefined {
  return antigravityTakesSystemPrompt(initialized)
    ? { antigravity: { systemPrompt: { append: ANTIGRAVITY_KARAS_HOST_PROMPT } } }
    : undefined
}
