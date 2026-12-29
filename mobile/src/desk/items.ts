import type { ChatNews, Item } from './types'

/** The part of a conversation the phone has: its items from number `start` on. */
export type Items = { start: number; items: Item[] }

/** Puts what is new into what is there. All from number `from` on is replaced. */
export function merge(had: Items | undefined, news: NonNullable<ChatNews['items']>): Items {
  if (!had || news.from <= news.start) {
    return { start: news.start, items: news.items }
  }
  const kept = had.items.slice(Math.max(0, news.start - had.start), news.from - had.start)
  return { start: news.start, items: [...kept, ...news.items] }
}

/** Steps and thoughts between two messages, which are folded into one line. */
export type Block = { kind: 'steps'; id: string; items: Item[] } | { kind: 'item'; id: string; item: Item }

export function blocks(items: Item[]): Block[] {
  const out: Block[] = []
  for (const item of items) {
    const quiet = item.kind === 'thinking' || (item.kind === 'step' && !item.agents.length)
    const last = out.at(-1)
    if (!quiet) {
      out.push({ kind: 'item', id: item.id, item })
    } else if (last?.kind === 'steps') {
      last.items.push(item)
    } else {
      out.push({ kind: 'steps', id: item.id, items: [item] })
    }
  }
  return out
}
