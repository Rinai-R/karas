import type { Mark } from '../ui/avatar'
import { agentName, tr } from '../i18n'
import type { Computer } from './computer'
import type { Bot, Home, Session, Topic } from './types'

/** Something of a computer's, and the computer it is on. */
export type On<T> = { computer: Computer; it: T }

const RANK = { asks: 0, failed: 1, working: 2, background: 2, done: 3 }

export const markOf = (session: Session): Mark =>
  session.state === 'asks' || session.state === 'failed' || session.state === 'working'
    ? session.state
    : undefined

export function stateText(state: Session['state']): string {
  switch (state) {
    case 'asks':
      return tr('Waiting for you', '等你处理')
    case 'failed':
      return tr('Failed', '出错了')
    case 'working':
      return tr('Working', '进行中')
    case 'background':
      return tr('Still running in the background', '后台还在跑')
    case 'done':
      return tr('Idle', '空闲')
  }
}

/** What is new in a session, in one line. */
export function sayOf(session: Session): string {
  if (session.state === 'failed') {
    return session.error || stateText('failed')
  }
  if (session.state === 'working' || session.state === 'background') {
    return stateText(session.state)
  }
  return session.say || stateText(session.state)
}

export const byState = (a: Session, b: Session): number => RANK[a.state] - RANK[b.state] || b.at - a.at

export const homeOf = (home: Home, bot: Bot): Session | undefined =>
  home.sessions.find((session) => session.id === bot.home)

/** The sessions a bot has beside its main one. Those of topics are found in the topic. */
export const workersOf = (home: Home, bot: Bot): Session[] =>
  home.sessions.filter((s) => s.bot === bot.id && s.id !== bot.home && !s.topic).sort(byState)

export const topicsOf = (home: Home, bot: Bot): Topic[] =>
  home.topics
    .filter((topic) => topic.members.some((member) => member.bot === bot.id))
    .sort((a, b) => Number(a.archived) - Number(b.archived) || b.at - a.at)

/** Sessions that belong to no bot and no topic. */
export const loose = (home: Home): Session[] =>
  home.sessions
    .filter((s) => !s.bot && !s.topic && !home.bots.some((bot) => bot.home === s.id))
    .sort(byState)

/** Something that waits for the user, and that a bot speaks for on the home page. */
export type Ask = { session: Session } | { topic: Topic }

/** What waits in the sessions and topics of a bot. A topic's questions are its lead's to tell. */
export function asksOf(home: Home, bot: Bot): Ask[] {
  const main = homeOf(home, bot)
  const own = [...(main ? [main] : []), ...workersOf(home, bot)]
  return [
    ...own.filter((session) => session.state === 'asks').map((session) => ({ session })),
    ...home.topics
      .filter((topic) => topic.open && !topic.archived && leads(topic, bot))
      .map((topic) => ({ topic }))
  ]
}

const leads = (topic: Topic, bot: Bot): boolean =>
  topic.members.find((member) => member.id === topic.lead)?.bot === bot.id

export function askText(ask: Ask, main?: string): string {
  if ('topic' in ask) {
    return tr(`Asked in “${ask.topic.title}”`, `「${ask.topic.title}」里有问题等你回答`)
  }
  const { session } = ask
  const text = sayOf(session)
  return session.id === main ? text : tr(`“${session.title}”: ${text}`, `「${session.title}」${text}`)
}

export const titleOf = (session: Session): string => session.title || agentName(session.agent)

/** Whether anything on this computer waits for the user. */
export const waits = (computer: Computer): boolean =>
  !!computer.home &&
  (computer.home.sessions.some((session) => session.state === 'asks' && !session.topic) ||
    computer.home.topics.some((topic) => topic.open > 0 && !topic.archived))
