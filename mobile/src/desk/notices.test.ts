import { expect, it, vi } from 'vitest'
import type { Bot, Home, Session, Topic } from './types'

vi.mock('../i18n', () => ({ tr: (en: string) => en, agentName: (agent: string) => agent }))
const { compare } = await import('./notices')

const session = (id: string, more: Partial<Session> = {}): Session => ({
  id, title: `Title ${id}`, agent: 'omp', machine: null, folder: '/', state: 'done', error: '', say: 'Said', at: 1, turn: 1, seen: 1, ...more
})
const ann: Bot = { id: 'ann', name: 'Ann', mascot: '', color: '', photo: false, glyph: '', prompt: '', home: 'main' }
const topic = (more: Partial<Topic>): Topic => ({
  id: 'x', title: 'Release', lead: 'm', members: [{ id: 'm', name: 'Ann', bot: 'ann', agent: 'omp', session: 'main' }],
  archived: false, paused: false, latest: 1, read: 1, at: 1, open: 0, say: 'Which date?', ...more
})
const home = (sessions: Session[], topics: Topic[] = []): Home => ({
  computer: 'mac', online: true, agents: [], folders: [], bots: [ann], sessions, topics
})
const news = (before: Home, now: Home, level: 'all' | 'asks' | 'none' = 'all') => {
  const { tell, over } = compare(before, now, () => level)
  return [tell.map((n) => `${n.title}: ${n.text}${n.waits ? ' !' : ''}${n.quiet ? ' (quiet)' : ''}`), over]
}

it('tells what waits for the user, and takes it back once it does not', () => {
  const [before, asks] = [home([session('a')]), home([session('a', { state: 'asks', say: 'Run it?', at: 2 })])]
  expect(news(before, asks, 'asks')).toEqual([['Title a: Run it? !'], []])
  expect(news(asks, asks)).toEqual([[], []])
  expect(news(before, asks, 'none')).toEqual([[], []])
  // The question is only read from the screen a moment later.
  const read = home([session('a', { state: 'asks', say: 'Run ls?', at: 2 })])
  expect(news(asks, read)).toEqual([['Title a: Run ls? ! (quiet)'], []])
  const next = home([session('a', { state: 'asks', say: 'And this?', at: 3 })])
  expect(news(read, next)).toEqual([['Title a: And this? !'], []])
  expect(news(next, home([session('a', { state: 'working', at: 4 })]))).toEqual([[], ['session:a']])
})

it('tells what is done if nobody saw it, but leaves the work of a bot to the bot', () => {
  const before = home([session('a', { state: 'working' }), session('main', { state: 'working' }), session('w', { state: 'working', bot: 'ann' })])
  const done = { turn: 2, at: 2, say: 'All good' }
  const now = home([session('a', done), session('main', done), session('w', { ...done, bot: 'ann' }), session('new', done)])
  expect(news(before, now)).toEqual([['Title a: All good', 'Ann: All good'], []])
  expect(news(before, now, 'asks')).toEqual([[], []])
  const seen = home(now.sessions.map((s) => ({ ...s, seen: 2 })))
  expect(news(now, seen)).toEqual([[], ['session:a', 'session:main', 'session:new']])
  expect(news(before, seen)).toEqual([[], []])
})

it('tells of a question in a topic once, and not of its members', () => {
  const asks = session('m1', { state: 'asks', topic: 'x' })
  const [before, now] = [home([], [topic({})]), home([asks], [topic({ open: 1 })])]
  expect(news(before, now)).toEqual([['Release: Which date? !'], []])
  expect(news(now, now)).toEqual([[], []])
  expect(news(now, before)).toEqual([[], ['topic:x']])
})
