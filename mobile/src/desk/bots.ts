import type { Computer } from './computer'
import type { Bot } from './types'

/** What the user changed of a bot, or chose for a new one. */
export type BotChanges = Partial<Pick<Bot, 'name' | 'prompt' | 'mascot'>>

/** Changes a bot, or makes one if there is no `id`. The computer takes a name or prompt that is
 * left out for an empty one, so what didn't change goes along as it is there now. Not the face: the
 * bot may have a picture of the user's own. */
export function saveBot(
  computer: Pick<Computer, 'ask' | 'home'>,
  id: string | undefined,
  changes: BotChanges
): Promise<unknown> {
  const bot = computer.home?.bots.find((b) => b.id === id)
  const { name = '', prompt = '' } = { ...bot, ...changes }
  return computer.ask('bot.save', { id, name: name.trim(), prompt, mascot: changes.mascot })
}
