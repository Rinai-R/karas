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

/** A message as the user wrote it: files that went with it stand before it, each as `@` and its
 * path on the computer, of which only the name says something. */
export function written(text: string): { files: string[]; text: string } {
  const lines = text.split('\n')
  const first = lines.findIndex((line) => !/^@\/.*\/files\/[^/]+\/[^/]+$/.test(line))
  const count = first < 0 ? lines.length : first
  return {
    files: lines.slice(0, count).map((line) => line.slice(line.lastIndexOf('/') + 1)),
    text: lines.slice(count).join('\n')
  }
}
