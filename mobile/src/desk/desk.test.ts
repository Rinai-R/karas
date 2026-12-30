import { expect, it } from 'vitest'
import { encodeBase64Url } from '../link/pairing-encoding'
import { readInvite } from './invite'
import { blocks, called, merge, rows, turns, voice, written } from './items'
import type { Item, Sender } from './types'

const say = (id: string, text = id): Item => ({ id, time: '', kind: 'assistant', text })
const ids = (list: Item[]): string => list.map((item) => item.id).join('')
const step = (id: string, agents = 0): Item => ({
  id,
  time: '',
  kind: 'step',
  does: 'run',
  name: 'bash',
  summary: '',
  done: true,
  failed: false,
  added: 0,
  removed: 0,
  started: null,
  ended: null,
  agents: Array.from({ length: agents }, () => ({ id: 'x', state: 'done', started: null, ended: null }))
})

it('takes news of a conversation as the computer tells them', () => {
  let had = merge(undefined, { start: 4, from: 4, items: [say('e'), say('f')] })
  // The last one goes on and another follows, while the first leaves the window.
  had = merge(had, { start: 5, from: 5, items: [say('f'), say('g')] })
  expect([had.start, ids(had.items)]).toEqual([5, 'fg'])
  had = merge(had, { start: 6, from: 7, items: [say('h')] })
  expect([had.start, ids(had.items)]).toEqual([6, 'gh'])
  // More of the past.
  had = merge(had, { start: 2, from: 2, items: ['c', 'd', 'e', 'f', 'g', 'h'].map((id) => say(id)) })
  expect([had.start, ids(had.items)]).toEqual([2, 'cdefgh'])
  // Taken back.
  had = merge(had, { start: 2, from: 4, items: [] })
  expect(ids(had.items)).toBe('cd')
})

it('folds steps and thoughts together, but not those with subagents', () => {
  const list = [say('a'), step('b'), { id: 'c', time: '', kind: 'thinking' } as Item, step('d', 2), step('e')]
  expect(blocks(list).map((b) => (b.kind === 'steps' ? ids(b.items) : b.id))).toEqual(['a', 'bc', 'd', 'e'])
})

it('folds the way to an answer once the turn is over', () => {
  const ask = (id: string): Item => ({ id, time: '', kind: 'user', text: id, images: 0, sender: '' })
  const error: Item = { id: 'x', time: '', kind: 'error', text: 'x' }
  const shape = (items: Item[], working = false, fold = true): string =>
    turns(blocks(items), working, fold)
      .map((b) => (b.kind === 'item' ? b.id + (b.last ? '!' : '') : `(${b.kind === 'turn' ? b.blocks.map((i) => i.id).join('') : ids(b.items)})`))
      .join(' ')
  const items = [ask('1'), step('a'), say('b'), step('c'), say('d'), ask('2'), step('e'), say('f'), step('g'), say('h')]
  expect(shape(items)).toBe('1 (abc) d! 2 (efg) h!')
  // The one at work stays open, and so do all if steps are to be listed.
  expect(shape(items, true)).toBe('1 (abc) d! 2 (e) f (g) h')
  expect(shape(items, false, false)).toBe('1 (a) b (c) d! 2 (e) f (g) h!')
  // Nothing is hidden that went wrong, nor a turn that has no answer.
  expect(shape([ask('1'), step('a'), error, step('b'), say('c')])).toBe('1 (a) x (b) c!')
  expect(shape([ask('1'), step('a'), say('b'), step('c')])).toBe('1 (a) b (c)')
})

it('reads what a topic told a session', () => {
  const end =
    '\n\nNobody in the topic sees this session. Do the work here.\n/bin/Karas topic post ab12 "<text>"   @Name calls'
  expect(
    called(
      '[Topic "Fix "it""] You are Mochi in this group chat with the user and Codex.' +
        '\n\n#3 from the user:\nTwo\n\nparts\nFile: /a/b.ts' +
        '\n\n#5 from Codex, a question:\nReally?' +
        '\n\nAlso new:\n- #4 Codex: hm' +
        end
    )
  ).toEqual({
    title: 'Fix "it"',
    topic: 'ab12',
    posts: [
      { number: 3, name: 'the user', kind: 'note', text: 'Two\n\nparts\nFile: /a/b.ts' },
      { number: 5, name: 'Codex', kind: 'question', text: 'Really?' }
    ]
  })
  expect(called('About [Topic "x"]')).toBeUndefined()
})

it('tells what another session sent from what the user wrote', () => {
  const ann: Sender = {
    name: 'Ann',
    bot: { id: 'ann', name: 'Ann', mascot: 'J1', color: '', photo: false, glyph: 'A' },
    agent: 'omp',
    session: 't2'
  }
  const shop: Sender = { name: 'Shop checkout', bot: null, agent: 'claude', session: 't3' }
  const from = (sender: string, text = 'Do it') => voice({ text, sender }, { t2: ann, 't3 shop': shop })
  expect(from('')).toEqual({ from: 'user' })
  expect(from('t2')).toEqual({ from: 'session', sender: ann })
  expect(from('t3 shop')).toEqual({ from: 'session', sender: shop })
  // Nobody knows it anymore, or the computer is too old to tell.
  const gone = { bot: null, agent: null, session: null }
  expect(from('t9')).toEqual({ from: 'session', sender: { name: 't9', ...gone } })
  expect(from('t9 my review')).toEqual({ from: 'session', sender: { name: 'my review', ...gone } })
  expect(from('t2', '[Topic "Trip"] New').from).toBe('topic')
})

it('estimates how many lines a message takes', () => {
  expect(rows('One\n\nthree')).toBe(3)
  expect(rows('a'.repeat(36))).toBe(1)
  expect(rows('a'.repeat(37))).toBe(2)
  // Chinese letters are twice as wide.
  expect(rows('行'.repeat(18))).toBe(1)
  expect(rows('行'.repeat(19))).toBe(2)
  expect(rows('a'.repeat(36), 1.25)).toBe(2)
})

it('only takes a code that is an invitation', () => {
  const invite = { server: 'https://a.b', ticket: 't', host: { deviceId: 'd', identityKey: 'k' }, expiresAt: 1 }
  const code = (value: unknown): string => encodeBase64Url(new TextEncoder().encode(JSON.stringify(value)))
  expect(readInvite(` ${code(invite)}\n`)).toEqual(invite)
  expect(readInvite(code({ ...invite, host: null }))).toBeUndefined()
  expect(readInvite('https://example.com')).toBeUndefined()
})

it('tells files that went with a message from what was written', () => {
  const at = '@/Users/me/state/herdr-core/default/files/t6'
  expect(written(`${at}/a b.txt\n${at}/c.pdf\nRead\nthese`)).toEqual({ files: ['a b.txt', 'c.pdf'], text: 'Read\nthese' })
  expect(written(`${at}/a.txt`)).toEqual({ files: ['a.txt'], text: '' })
  expect(written('@/etc/hosts is odd')).toEqual({ files: [], text: '@/etc/hosts is odd' })
})
