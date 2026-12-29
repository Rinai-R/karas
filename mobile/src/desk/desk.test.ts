import { expect, it } from 'vitest'
import { encodeBase64Url } from '../link/pairing-encoding'
import { readInvite } from './invite'
import { blocks, merge, written } from './items'
import type { Item } from './types'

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
