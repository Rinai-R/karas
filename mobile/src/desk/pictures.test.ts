import { beforeEach, expect, it, vi } from 'vitest'
import type { Computer } from './computer'
import { brokenEmbed, keyOf, readEmbed } from './embed'
import { sketchOf } from './sketches'
import type { Picture, Sketch } from './types'

const disk = vi.hoisted(() => new Map<string, Uint8Array>())
vi.mock('../disk', () => ({
  keptPicture: (computer: string, name: string) => (disk.has(`${computer}/${name}`) ? `kept:${computer}/${name}` : undefined),
  keepPicture: (computer: string, name: string, bytes: Uint8Array) => {
    disk.set(`${computer}/${name}`, bytes)
    return `kept:${computer}/${name}`
  },
  headOf: (uri: string, length: number) => disk.get(uri.slice('kept:'.length))!.slice(0, length)
}))
vi.mock('./computer', () => ({ Lost: class Lost extends Error {} }))

const id = (n: number): string => n.toString(16).padStart(32, '0')
const picture = (n: number): Picture => ({ id: id(n), src: null, width: 8, height: 8 })
type Asked = { method: string; params: { id: string; full: boolean }; answer: (pieces: number[][], bytes?: number) => void; fail: (why: Error) => void }

function computer(): { computer: Computer; asked: Asked[] } {
  const asked: Asked[] = []
  const ask = (method: string, params: Asked['params'], __: unknown, ___: unknown, onBytes: (piece: Uint8Array) => void) =>
    new Promise((resolve, fail) => {
      const answer: Asked['answer'] = (pieces, bytes = pieces.flat().length) => {
        pieces.forEach((piece) => onBytes(new Uint8Array(piece)))
        resolve({ type: 'image/png', bytes })
      }
      asked.push({ method, params, answer, fail })
    })
  return { computer: { id: 'mac', draws: true, ask } as unknown as Computer, asked }
}

const settled = (): Promise<void> => new Promise((resolve) => setTimeout(resolve))
let store: typeof import('./pictures')
beforeEach(async () => {
  disk.clear()
  vi.resetModules()
  store = await import('./pictures')
})

it('fetches a picture once and finds it on the phone from then on', async () => {
  const { computer: mac, asked } = computer()
  const heard = vi.fn()
  store.onPictures(heard)
  store.wantPicture(mac, 't1', picture(1))
  store.wantPicture(mac, 't1', picture(1))
  expect(asked.map((a) => a.params)).toEqual([{ session: 't1', id: id(1), full: false }])
  asked[0]!.answer([[1, 2], [3]])
  await settled()
  expect([...disk.values()].map((bytes) => [...bytes])).toEqual([[1, 2, 3]])
  expect(store.gotPicture(mac, picture(1))?.uri).toBe(`kept:mac/${id(1)}-small`)
  expect(heard).toHaveBeenCalled()
  store.wantPicture(mac, 't1', picture(1))
  // The large one is another, and after a restart the small one is still here.
  store.wantPicture(mac, 't1', picture(1), true)
  expect(asked.map((a) => a.params.full)).toEqual([false, true])
  vi.resetModules()
  const later = await import('./pictures')
  later.wantPicture(mac, 't1', picture(1))
  expect(later.gotPicture(mac, picture(1))?.uri).toBeTruthy()
  expect(asked.length).toBe(2)
})

it('fetches few at once, and what was looked at last before the others', async () => {
  const { computer: mac, asked } = computer()
  for (let n = 1; n <= 6; n++) {
    store.wantPicture(mac, 't1', picture(n))
  }
  expect(asked.length).toBe(3)
  asked[0]!.answer([[1]])
  await settled()
  expect(asked.map((a) => a.params.id)).toEqual([1, 2, 3, 6].map(id))
})

it('says what went wrong and only tries again when told', async () => {
  const { computer: mac, asked } = computer()
  store.wantPicture(mac, 't1', picture(1))
  asked[0]!.fail(new Error('gone'))
  await settled()
  expect(store.gotPicture(mac, picture(1))?.trouble).toEqual(new Error('gone'))
  expect(store.wasLost(store.gotPicture(mac, picture(1)))).toBe(false)
  store.wantPicture(mac, 't1', picture(1))
  expect(asked.length).toBe(1)
  store.wantPicture(mac, 't1', picture(1), false, true)
  expect(store.gotPicture(mac, picture(1))).toBeUndefined()
  // It breaks off: half a picture is none.
  asked[1]!.answer([[1, 2]], 5)
  await settled()
  expect(store.wasLost(store.gotPicture(mac, picture(1)))).toBe(true)
  expect(disk.size).toBe(0)
  store.wantPicture(mac, 't1', { ...picture(1), id: '../../secret' })
  expect(asked.length).toBe(2)
})

it('reads what HTML embeds, but not what only looks like it', () => {
  const read = (text: string) => readEmbed(text)?.embed
  expect(read('<img src="a b.png" alt=\'x > "y"\' width=300 />')).toEqual({ kind: 'image', src: 'a b.png', alt: 'x > "y"', width: '300' })
  expect(read('<IMG\n  src=a.png\n  title="A &amp; B">')).toEqual({ kind: 'image', src: 'a.png', alt: 'A & B', width: '' })
  expect(read('<iframe src="https://x.dev?a=1&amp;b=2"></iframe>')).toEqual({ kind: 'page', url: 'https://x.dev?a=1&b=2', title: 'https://x.dev?a=1&b=2' })
  expect(['<image src="a">', '<img', '<img src="a', '<imgs>', '< img>'].map(read)).toEqual(Array(5).fill(undefined))
  const broken = ['a <', 'a <img src="b', 'a <iframe', 'a <b', 'a < b', 'a <img src="b">', 'a <imgs x']
  expect(broken.map(brokenEmbed)).toEqual([-1, 2, 2, -1, -1, -1, -1])
  // A long one is read at once.
  const long = `<img src="data:image/png;base64,${'A'.repeat(3_000_000)}">`
  expect(readEmbed(long)?.end).toBe(long.length)
  expect(brokenEmbed(long.slice(0, -2))).toBe(0)
})

it('finds a picture by what stands in the text', () => {
  const data = `data:image/png;base64,${'A'.repeat(500)}`
  // As karas-core's `short` has it.
  expect(keyOf(data, encodeURI)).toBe(`data#522:${data.slice(0, 64)}:${'A'.repeat(96)}`)
  expect(keyOf(keyOf(data, encodeURI), encodeURI)).toBe(keyOf(data, encodeURI))
  expect(keyOf('/tmp/图 1.png', encodeURI)).toBe(encodeURI('/tmp/图 1.png'))
  expect(store.withoutMarks('[Image #1, 1568x1109] [Image #2]\nLook')).toBe('Look')
  expect(store.withoutMarks('[Image #1] Look [Image #2]')).toBe('Look [Image #2]')
})

/** How a PNG of 300 × 40 pixels begins. */
const PNG = [0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 1, 44, 0, 0, 0, 40, 8, 6]
const sketch = (source: string, more: Partial<Sketch> = {}): Picture =>
  sketchOf({ kind: 'math', source, dark: false, ink: '#000000', ground: '#ffffff', size: 18, scale: 3, ...more })!

it('has a formula drawn once for each look, and knows its size from then on', async () => {
  const { computer: mac, asked } = computer()
  store.wantPicture(mac, 't1', sketch('a^2'))
  // The same in another message.
  store.wantPicture(mac, 't2', sketch('a^2'))
  store.wantPicture(mac, 't1', sketch('a^2', { dark: true }))
  store.wantPicture(mac, 't1', sketch('a^2'), true)
  expect(asked.map(({ method, params }) => [method, params])).toMatchObject([
    ['draw', { kind: 'math', source: 'a^2', dark: false, scale: 3 }],
    ['draw', { dark: true, scale: 3 }],
    ['draw', { dark: false, scale: 6 }]
  ])
  asked[0]!.answer([PNG])
  await settled()
  const size = { width: 300, height: 40 }
  expect(store.gotPicture(mac, sketch('a^2'))).toMatchObject({ size })
  vi.resetModules()
  const later = await import('./pictures')
  later.wantPicture(mac, 't1', sketch('a^2'))
  expect(later.gotPicture(mac, sketch('a^2'))).toMatchObject({ size })
  expect(asked.length).toBe(3)
})

it('asks an older computer for no drawing, and none again for what it refused', async () => {
  const { computer: mac, asked } = computer()
  store.wantPicture({ ...mac, draws: false } as Computer, 't1', sketch('a'))
  expect(asked.length).toBe(0)
  store.wantPicture(mac, 't1', sketch('a'))
  asked[0]!.fail(new Error('this can\'t be drawn'))
  await settled()
  store.wantPicture(mac, 't1', sketch('a'))
  expect(asked.length).toBe(1)
  expect(store.gotPicture(mac, sketch('a'))?.uri).toBeUndefined()
  expect([' ', 'x'.repeat(20_001)].map((source) => sketch(source))).toEqual([undefined, undefined])
})
