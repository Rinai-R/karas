/** Why a bot will never read or answer a request, with the words its sender hears after the bot's name. */
const HAPPENED = {
  paused: ' was paused',
  deleted: ' was deleted',
  'new-chat': ' started a new Chat',
  'chat-deleted': "'s chat was deleted",
  'moved-to-terminal': ' moved to a terminal'
}

/** The two it does not cause itself are worded where the notice is written. */
export type BotRequestDropReason = keyof typeof HAPPENED | 'withdrawn' | 'unpaired'

export function isBotRequestDropReason(why: string): why is BotRequestDropReason {
  return why === 'withdrawn' || why === 'unpaired' || Object.hasOwn(HAPPENED, why)
}

export function botRequestDropHappened(why: keyof typeof HAPPENED): string {
  return HAPPENED[why]
}
