import { tr } from '../i18n'
import type { Notify } from '../settings'
import { sayOf, titleOf } from './look'
import type { Bot, Home, Session, Topic } from './types'

/** Something to tell the user of while the app isn't open. */
export type Notice = {
  /** The same thing has the same one. */
  key: string
  title: string
  text: string
  to: { session: string } | { topic: string }
  /** It goes no further without the user. */
  waits: boolean
  /** It was told before, and now more is known. */
  quiet: boolean
}

export const levelOf = (bot: Bot | undefined, all: Notify, bots: Record<string, Notify>): Notify =>
  (bot && bots[bot.id]) ?? all

const waits = (session: Session): boolean => session.state === 'asks' || session.state === 'failed'
const isNew = (session: Session): boolean => session.state === 'done' && session.turn > (session.seen ?? 0)

const mainOf = (home: Home, session: Session): Bot | undefined =>
  home.bots.find((bot) => bot.home === session.id)
const ownerOf = (home: Home, session: Session): Bot | undefined =>
  mainOf(home, session) ?? home.bots.find((bot) => bot.id === session.bot)
const leadOf = (home: Home, topic: Topic): Bot | undefined => {
  const lead = topic.members.find((member) => member.id === topic.lead)
  return home.bots.find((bot) => bot.id === lead?.bot)
}

/** What of a computer the user should know of right now, by its key. What a bot's sessions finish
 * is for the bot to tell, and what members of a topic ask is asked in the topic. */
function standing(home: Home): Map<string, 'waits' | 'done'> {
  const found = new Map<string, 'waits' | 'done'>()
  for (const session of home.sessions) {
    if (session.topic) {
      continue
    }
    if (waits(session)) {
      found.set(`session:${session.id}`, 'waits')
    } else if (isNew(session) && (!session.bot || mainOf(home, session))) {
      found.set(`session:${session.id}`, 'done')
    }
  }
  for (const topic of home.topics) {
    if (topic.open && !topic.archived) {
      found.set(`topic:${topic.id}`, 'waits')
    }
  }
  return found
}

/** What there is to tell between two looks at a computer, and what doesn't need to be told anymore. */
export function compare(
  before: Home,
  now: Home,
  level: (bot: Bot | undefined) => Notify
): { tell: Notice[]; over: string[] } {
  const [had, has] = [standing(before), standing(now)]
  const over = [...had.keys()].filter((key) => had.get(key) !== has.get(key))
  const tell: Notice[] = []
  const add = (bot: Bot | undefined, notice: Omit<Notice, 'quiet'>, quiet: boolean): void => {
    const wanted = level(bot)
    if (wanted === 'all' || (wanted === 'asks' && notice.waits)) {
      tell.push({ ...notice, quiet })
    }
  }
  for (const session of now.sessions) {
    const key = `session:${session.id}`
    const kind = has.get(key)
    const was = before.sessions.find((s) => s.id === session.id)
    const text = sayOf(session)
    const same = had.get(key) === kind && was?.at === session.at && was.turn === session.turn
    if (!kind || (same && was && sayOf(was) === text)) {
      continue
    }
    // One that is new to the phone may have been done for long.
    if (kind === 'done' && !was) {
      continue
    }
    const main = mainOf(now, session)
    const notice = { key, title: main?.name ?? titleOf(session), text, to: { session: session.id }, waits: kind === 'waits' }
    add(ownerOf(now, session), notice, same)
  }
  for (const topic of now.topics) {
    const key = `topic:${topic.id}`
    const open = before.topics.find((t) => t.id === topic.id)?.open ?? 0
    if (has.has(key) && topic.open > open) {
      const text = topic.say || tr('A question waits for you', '有问题等你回答')
      add(leadOf(now, topic), { key, title: topic.title, text, to: { topic: topic.id }, waits: true }, false)
    }
  }
  return { tell, over }
}
