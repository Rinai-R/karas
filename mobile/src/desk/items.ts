import type { ChatNews, Item, Sender } from './types'

/** The part of a conversation the phone has: its items from number `start` on. */
export type Items = { start: number; items: Item[] }

/** Puts what is new into what is there. All from number `from` on is replaced. The computer only tells
 * of the last ones, but what came before stays: it may be what one reads. */
export function merge(had: Items | undefined, news: NonNullable<ChatNews['items']>): Items {
  const { start, from, items } = news
  if (!had) {
    return { start, items }
  }
  const at = from - had.start
  // What didn't change stays the same object, or all of it would be drawn anew and the list lose its place.
  const now = items.map((item, n) => {
    const was = had.items[at + n]
    return was?.id === item.id && JSON.stringify(was) === JSON.stringify(item) ? was : item
  })
  // With a new connection it tells of all anew, and then it may be another conversation.
  const goesOn = from > start || (at > 0 && !!items[0] && had.items[at]?.id === items[0].id)
  return goesOn ? { start: had.start, items: [...had.items.slice(0, at), ...now] } : { start, items: now }
}

/** Steps and thoughts between two messages, which are folded into one line, or all that led to an
 * answer. `last` ends what was asked for. */
export type Block =
  | { kind: 'steps'; id: string; items: Item[] }
  | { kind: 'item'; id: string; item: Item; last?: boolean }
  | { kind: 'turn'; id: string; blocks: Block[] }

/** Whether two blocks show the same. What didn't change is the same item each time. */
export function isSame(a: Block, b: Block): boolean {
  if (a.kind === 'item' && b.kind === 'item') {
    return a.item === b.item && a.last === b.last
  }
  if (a.kind === 'steps' && b.kind === 'steps') {
    return a.items.length === b.items.length && a.items.every((item, at) => item === b.items[at])
  }
  return (
    a.kind === 'turn' &&
    b.kind === 'turn' &&
    a.blocks.length === b.blocks.length &&
    a.blocks.every((block, at) => isSame(block, b.blocks[at]!))
  )
}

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

function finish(turn: Block[], fold: boolean): Block[] {
  const answer = turn.at(-1)
  if (answer?.kind !== 'item' || answer.item.kind !== 'assistant') {
    return turn
  }
  const first = turn[0]!
  const from = first.kind === 'item' && first.item.kind === 'user' ? 1 : 0
  const way = turn.slice(from, -1)
  const smooth = way.every((block) => block.kind !== 'item' || block.item.kind !== 'error')
  const folds = fold && smooth && way.length > 1 && way.some((block) => block.kind === 'steps')
  return [
    ...turn.slice(0, from),
    // Named after its end, as more of its start may still be read.
    ...(folds ? [{ kind: 'turn' as const, id: `turn-${answer.id}`, blocks: way }] : way),
    { ...answer, last: true }
  ]
}

/** Marks where turns ended, and with `fold` leaves only the answer of each and one line for the
 * way to it. One that ended without an answer, or with an error on the way, stays as it is. */
export function turns(list: Block[], working: boolean, fold: boolean): Block[] {
  const all: Block[][] = [[]]
  for (const block of list) {
    if (block.kind === 'item' && block.item.kind === 'user') {
      all.push([])
    }
    all.at(-1)!.push(block)
  }
  return all.flatMap((turn, at) => (working && at === all.length - 1 ? turn : finish(turn, fold)))
}

export type Called = {
  title: string
  /** The topic's id. */
  topic?: string
  posts: { number: number; name: string; kind: 'note' | 'question' | 'decision'; text: string }[]
}

/** What a topic typed into the session of a member, as written in karas-core's `topic.rs`. */
export function called(text: string): Called | undefined {
  const title = /^\[Topic "(.*)"\]/.exec(text)?.[1]
  if (title === undefined) {
    return undefined
  }
  const [told = ''] = text.split(/\n\n(?:Also new:\n|Nobody in the topic sees this session\.)/)
  const parts = told.split(/\n\n#(\d+) from (.+?)(, a question|, settles #\d+)?:\n/)
  const posts: Called['posts'] = []
  for (let at = 1; at < parts.length; at += 4) {
    const tag = parts[at + 2]
    posts.push({
      number: Number(parts[at]),
      name: parts[at + 1]!,
      kind: !tag ? 'note' : tag === ', a question' ? 'question' : 'decision',
      text: parts[at + 3]!.trim()
    })
  }
  return { title, topic: / topic post (\S+) "<text>"/.exec(text)?.[1], posts }
}

/** Who a message is from that stands where the user's do: a topic, another session, or else the
 * user. */
export type Voice = { from: 'topic'; call: Called } | { from: 'session'; sender: Sender } | { from: 'user' }

export function voice(
  { text, sender }: Pick<Extract<Item, { kind: 'user' }>, 'text' | 'sender'>,
  senders: Record<string, Sender>
): Voice {
  const call = called(text)
  if (call) {
    return { from: 'topic', call }
  }
  if (!sender) {
    return { from: 'user' }
  }
  // `t7 review` is the terminal and what it is called, if it has a name.
  const [terminal, ...name] = sender.split(' ')
  const unknown: Sender = { name: name.join(' ') || terminal!, bot: null, agent: null, session: null }
  return { from: 'session', sender: senders[sender] ?? unknown }
}

/** Chinese, Japanese and Korean letters and emoji, which are twice as wide as others. */
const WIDE =
  /[\u1100-\u11ff\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe4f\uff00-\uff60\uffe0-\uffe6]|\p{Extended_Pictographic}/gu

/** About how many lines a text takes in a conversation on a narrow phone, with letters this much
 * larger than normal. */
export function rows(text: string, scale = 1): number {
  const room = 36 / scale
  return text.split('\n').reduce((sum, line) => {
    const width = line.length + (line.match(WIDE)?.length ?? 0)
    return sum + Math.max(1, Math.ceil(width / room))
  }, 0)
}

/** How a message starts, as a quotation to answer below. The desktop quotes as much of it. */
export const quotation = (text: string): string =>
  text
    .split(/\r?\n/, 4)
    .join('\n')
    .trim()
    .split('\n')
    .map((line) => `> ${line}`.trimEnd())
    .join('\n')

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
