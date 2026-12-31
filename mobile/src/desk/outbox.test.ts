import { beforeEach, expect, it, vi } from 'vitest'
import type { RemoteLink } from '../link/contract'
import { acceptRemoteStreams, createRemoteStreams } from '../link/streams'

const disk = new Map<string, string>()
vi.mock('../disk', () => ({
  load: (name: string) => (disk.has(name) ? JSON.parse(disk.get(name)!) : undefined),
  keep: (name: string, value: unknown) => void disk.set(name, JSON.stringify(value)),
  forget: (name: string) => void disk.delete(name),
  shotNow: (uri: string) => uri.replace('/old/', '/new/')
}))
vi.mock('expo-crypto', () => ({
  randomUUID: () => crypto.randomUUID(),
  getRandomValues: (bytes: Uint8Array) => crypto.getRandomValues(bytes)
}))
vi.mock('expo-localization', () => ({ getLocales: () => [{ languageCode: 'en' }], useLocales: () => [] }))
vi.mock('./files', () => ({ pieces: async () => ({ size: 0, pieces: [] }) }))

/** The app as it is after it was opened. */
async function open() {
  vi.resetModules()
  const outbox = await import('./outbox')
  const { Computer } = await import('./computer')
  const { draftOf } = await import('../settings')
  /** A computer, and what it hears. It answers once told to. */
  const connect = (queues: boolean) => {
    const ties = { keep: async () => {}, keepNear: () => {}, changed: () => {}, news: () => {} }
    const computer = new Computer({ peer: { deviceId: 'mac' } } as never, 'Phone', [], ties)
    computer.queues = queues
    const heard: Record<string, unknown>[] = []
    let answer: ((value: object, last?: boolean) => void) | undefined
    let cut = (): void => {}
    const plug = (): void => {
      const link = (): RemoteLink => ({ path: 'direct', send: () => {}, close: () => {}, onData: () => {}, onClose: () => {} })
      const [here, there] = [link(), link()]
      here.send = (data) => there.onData(data)
      there.send = (data) => here.onData(data)
      acceptRemoteStreams(there, (stream) => {
        stream.onData = (data) => {
          const { method, params } = JSON.parse(data as string)
          heard.push({ method, ...params })
          answer = (value, last = true) => {
            stream.send(JSON.stringify(value))
            if (last) {
              stream.close()
            }
          }
        }
      })
      const streams = createRemoteStreams(here, () => {})
      Object.assign(computer, { streams })
      cut = () => {
        Object.assign(computer, { streams: undefined })
        streams.close()
      }
    }
    plug()
    return { computer, heard, plug, cut: () => cut(), answer: (value: object, last?: boolean) => answer!(value, last) }
  }
  return { ...outbox, connect, draftOf }
}

const ON = {
  on: { tag: 'h1', text: '', selector: 'h1', source: '', html: '<h1>', url: 'localhost:5173', width: 412 },
  shot: { uri: '/1.jpg', width: 412, height: 800 }
}

const settled = (): Promise<void> => new Promise((done) => setTimeout(done, 5))

beforeEach(() => disk.clear())

it('sends a message again under the same id until the computer has it', async () => {
  const app = await open()
  const mac = app.connect(true)
  app.sendMessage(mac.computer, 't1', 'hello', [])
  expect(app.leaving('mac', 't1').map((m) => [m.text, m.state])).toEqual([['hello', 'going']])
  await settled()
  // It got there, but nobody hears of that.
  mac.cut()
  await settled()
  expect(app.leaving('mac', 't1')[0]!.state).toBe('going')
  mac.plug()
  app.sendRest(mac.computer)
  app.sendRest(mac.computer)
  await settled()
  expect(mac.heard.map((asked) => [asked.method, asked.text])).toEqual([['send', 'hello'], ['send', 'hello']])
  expect(mac.heard[1]!.id).toBe(mac.heard[0]!.id)
  mac.answer({ ok: { taken: true } })
  await settled()
  expect(app.leaving('mac', 't1')[0]!.state).toBe('taken')
  app.settle('mac', 't1', { held: false, items: [], done: [String(mac.heard[0]!.id)] })
  expect(app.leaving('mac', 't1')).toEqual([])
})

it('does not take a wait that was cut off for a message that was sent', async () => {
  const app = await open()
  const old = app.connect(false)
  app.sendMessage(old.computer, 't1', 'hello', [])
  await settled()
  old.answer({ ok: { waiting: true } }, false)
  await settled()
  expect(app.leaving('mac', 't1')[0]!.state).toBe('waiting')
  old.cut()
  await settled()
  expect(app.leaving('mac', 't1').map((m) => [m.text, m.state])).toEqual([['hello', 'unsure']])
  // Nor does it go twice by itself.
  old.plug()
  app.sendRest(old.computer)
  await settled()
  expect(old.heard.length).toBe(1)
  app.sendAgain(old.computer, app.leaving('mac', 't1')[0]!.id)
  await settled()
  old.answer({ ok: { sent: true } })
  await settled()
  expect(app.leaving('mac', 't1')).toEqual([])
})

it('keeps what was on its way when the app is closed, and says so instead of sending it', async () => {
  const app = await open()
  app.sendMessage(app.connect(true).computer, 't1', 'to a new one', [])
  app.sendMessage(app.connect(false).computer, 't1', 'to an old one', [])
  await settled()
  const again = await open()
  const mac = again.connect(true)
  again.sendRest(mac.computer)
  await settled()
  expect(mac.heard).toEqual([])
  expect(again.leaving('mac', 't1').map((m) => [m.text, m.state])).toEqual([
    ['to a new one', 'left'],
    ['to an old one', 'unsure']
  ])
})

it('gives a message back that the computer refuses', async () => {
  const app = await open()
  const mac = app.connect(true)
  app.sendMessage(mac.computer, 't1', 'hello', [])
  await settled()
  mac.answer({ error: 'this session is over', zh: '这个会话已经结束' })
  await settled()
  expect([app.leaving('mac', 't1'), app.draftOf('mac/t1')]).toEqual([[], 'hello'])

  const back = vi.fn()
  app.onRefused('mac', 't1', back)
  app.sendMessage(mac.computer, 't1', 'again', [])
  await settled()
  mac.answer({ error: 'this session is over' })
  await settled()
  expect(back.mock.calls[0]![0].text).toBe('again')
})

// Marks are imported after `open`, which starts all modules anew: before it they would be another app's.
it('has marks go with their message, and has them back if the computer refuses it', async () => {
  const app = await open()
  const { marksOf, setMarks } = await import('./markup')
  const mac = app.connect(true)
  const mark = (id: string) => ({ id, note: '', ...ON }) as never
  const ids = (): string[] => marksOf('mac/t1').map(({ id }) => id)
  const send = async (): Promise<void> => {
    app.sendMessage(mac.computer, 't1', 'Notes', [], { key: 'mac/t1', marks: marksOf('mac/t1') })
    await settled()
  }
  setMarks('mac/t1', [mark('a'), mark('b')])
  await send()
  expect(ids()).toEqual([])
  // An older computer only takes the text.
  expect(mac.heard[0]).toMatchObject({ text: 'Notes', lang: 'en', notes: [{ file: 0, notes: [{ text: '' }, { text: '' }] }] })
  setMarks('mac/t1', [mark('c')])
  mac.answer({ error: 'this session is over' })
  await settled()
  expect(ids()).toEqual(['a', 'b', 'c'])
  // They are what was written, so nothing is left in the composer.
  expect(app.draftOf('mac/t1')).toBe('')

  await send()
  // Nothing is lost with the connection.
  mac.cut()
  await settled()
  expect([ids(), app.leaving('mac', 't1').length]).toEqual([[], 1])
  mac.plug()
  app.sendRest(mac.computer)
  await settled()
  mac.answer({ ok: { taken: true } })
  await settled()
  app.settle('mac', 't1', { held: false, items: [], done: app.leaving('mac', 't1').map(({ id }) => id) })
  expect(ids()).toEqual([])
  expect(disk.has('marks')).toBe(false)
})

it('keeps what was marked or written while the message was made', async () => {
  const app = await open()
  const { marksOf, setMarks } = await import('./markup')
  const mac = app.connect(true)
  const mark = (id: string, note = '') => ({ id, note, ...ON }) as never
  const there = (): string[] => marksOf('mac/t1').map(({ id, note }) => id + note)
  for (const [answer, left] of [
    [{ ok: { taken: true } }, ['b, larger', 'c']],
    // It is there once, with the note as it is now.
    [{ error: 'this session is over' }, ['a', 'b, larger', 'c']]
  ] as const) {
    setMarks('mac/t1', [mark('a'), mark('b')])
    const marks = marksOf('mac/t1')
    setMarks('mac/t1', [mark('a'), mark('b', ', larger'), mark('c')])
    app.sendMessage(mac.computer, 't1', 'Notes', [], { key: 'mac/t1', marks })
    expect(there()).toEqual(['b, larger', 'c'])
    await settled()
    mac.answer(answer)
    await settled()
    app.settle('mac', 't1', { held: false, items: [], done: app.leaving('mac', 't1').map(({ id }) => id) })
    expect(there()).toEqual(left)
  }
})

it('knows which marks went with which message, also after the app was closed', async () => {
  const app = await open()
  const { marksOf, setMarks } = await import('./markup')
  const mac = app.connect(true)
  const mark = (id: string) => ({ id, note: '', ...ON, shot: { uri: `/old/${id}.jpg`, width: 1, height: 1 } }) as never
  for (const id of ['a', 'b']) {
    setMarks('mac/t1', [mark(id)])
    app.sendMessage(mac.computer, 't1', id, [], { key: 'mac/t1', marks: marksOf('mac/t1') })
    await settled()
  }
  const [first] = app.leaving('mac', 't1')
  app.settle('mac', 't1', { held: false, items: [], done: [first!.id] })
  // The answer is to the second.
  mac.answer({ error: 'this session is over' })
  await settled()
  expect(marksOf('mac/t1').map(({ id }) => id)).toEqual(['b'])

  await open()
  const again = await import('./markup')
  expect(again.marksOf('mac/t1').map(({ shot }) => shot!.uri)).toEqual(['/new/b.jpg'])
})
