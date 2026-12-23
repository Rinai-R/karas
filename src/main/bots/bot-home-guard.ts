import type { Bot } from '../../shared/bot-types'
import { runKeyedSerializedOperation } from '../../shared/concurrency/keyed-serialized-operations'

const transitions = new Map<string, Promise<void>>()
const admissions = new Map<string, Set<Promise<unknown>>>()

export function isBotHomeSwitching(botId: string): boolean {
  return transitions.has(botId)
}

export function assertBotChatWritable(bot: Pick<Bot, 'id' | 'surface'>): void {
  if (isBotHomeSwitching(bot.id)) {
    throw new Error('Bot Home is switching. Try again after the change finishes.')
  }
  if (bot.surface === 'tui') {
    throw new Error('surface_requires_terminal')
  }
}

// Keep existing per-person and per-session queues independent. A switch fences new
// admissions synchronously and drains operations that already chose a surface.
export async function admitBotHome<T>(botId: string, work: () => Promise<T>): Promise<T> {
  if (isBotHomeSwitching(botId)) {
    throw new Error('Bot Home is switching. Try again after the change finishes.')
  }
  const active = admissions.get(botId) ?? new Set<Promise<unknown>>()
  admissions.set(botId, active)
  const pending = Promise.resolve().then(work)
  active.add(pending)
  try {
    return await pending
  } finally {
    active.delete(pending)
    if (!active.size) {
      admissions.delete(botId)
    }
  }
}

export function changeBotHome<T>(botId: string, change: () => Promise<T>): Promise<T> {
  return runKeyedSerializedOperation(transitions, botId, async () => {
    const active = admissions.get(botId)
    if (active) {
      await Promise.allSettled(active)
    }
    return change()
  })
}
