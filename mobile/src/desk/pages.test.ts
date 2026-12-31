import { beforeEach, expect, it, vi } from 'vitest'
import type { RemoteStream } from '../link/contract'
import type { Computer } from './computer'
import { OpenPage } from './pages'

const phone = vi.hoisted(() => ({
  listening: new Set<number>(),
  /** Ports another app on the phone has. */
  taken: new Set<number>(),
  closed: [] as number[],
  said: new Map<number, string | null>(),
  connect: (_: { port: number; id: number }): void => {}
}))
vi.mock('../../modules/karas-ports', () => ({
  ports: {
    addListener: (_: string, heard: typeof phone.connect) => {
      phone.connect = heard
      return { remove: () => (phone.connect = () => {}) }
    },
    listen: async (port: number) => {
      const got = port && !phone.taken.has(port) ? port : 40_000 + phone.listening.size
      phone.listening.add(got)
      return got
    },
    unlisten: (port: number) => phone.listening.delete(port),
    read: async (id: number) => {
      const said = phone.said.get(id)
      return said ? new TextEncoder().encode(said) : null
    },
    write: async () => {},
    close: (id: number) => phone.closed.push(id)
  }
}))
vi.mock('../disk', () => ({ keep: vi.fn(), load: vi.fn(), forget: vi.fn() }))
vi.mock('../i18n', () => ({ tr: (en: string) => en }))
vi.mock('./computer', () => ({ Lost: class Lost extends Error {}, whyOf: (error: string) => error }))

/** Lets all promises that can go on do so. No time passes. */
const settle = async (): Promise<void> => {
  for (let at = 0; at < 80; at++) {
    await Promise.resolve()
  }
}

type Asked = { params: Record<string, unknown>; stream: RemoteStream }

/** A computer on which these ports answer. */
function computer(open: number[]) {
  const asked: Asked[] = []
  const fake = {
    ask: async () => ({ ports: open.map((port) => ({ port, program: 'node' })) }),
    open: (_: string, params: Record<string, unknown>) => {
      const stream: RemoteStream = { send: vi.fn(), close: vi.fn(), onData: () => {}, onClose: () => {} }
      asked.push({ params, stream })
      queueMicrotask(() => {
        const there = params.file !== undefined || open.includes(Number(params.port))
        stream.onData(JSON.stringify(there ? { ok: params.file ? { path: '/a.html' } : {} } : { error: 'nothing listens' }))
        if (!there) {
          stream.onClose()
        }
      })
      return stream
    }
  }
  return { asked, computer: fake as unknown as Computer }
}

const shop = { port: 5173, host: 'localhost', path: '/' }

beforeEach(() => {
  phone.listening.clear()
  phone.taken.clear()
  phone.said.clear()
  phone.closed.length = 0
})

it('keeps the address of the computer, and closes all it opened', async () => {
  const { asked, computer: at } = computer([5173, 3100])
  const page = new OpenPage(at, 's', shop, () => {})
  // As the screen does once it hears that the computer is there.
  void page.connect()
  await settle()
  expect(page.state).toEqual({ at: 'open', url: 'http://localhost:5173/' })
  expect(asked.map(({ params }) => params.port)).toEqual([5173])
  expect(phone.listening.has(3100)).toBe(true)
  page.close()
  expect(phone.listening.size).toBe(0)
  expect(asked[0]!.stream.close).toHaveBeenCalled()
})

it('has a new secret each time a page is opened', async () => {
  const { asked, computer: at } = computer([5173])
  const pages = [1, 2, 3].map(() => new OpenPage(at, 's', shop, () => {}))
  await settle()
  const secrets = asked.map(({ params }) => String(params.secret))
  expect(new Set(secrets).size).toBe(3)
  expect(secrets.every((secret) => /^[0-9a-f]{32}$/.test(secret))).toBe(true)
  pages.forEach((page) => page.close())
})

it('asks for a port only if the page itself needs it, and opens it only if it may', async () => {
  const { asked, computer: at } = computer([5173, 3100])
  const page = new OpenPage(at, 's', shop, () => {})
  await settle()
  phone.said.set(1, 'GET / HTTP/1.1\r\nUser-Agent: Another app\r\n\r\n')
  phone.connect({ port: 3100, id: 1 })
  await settle()
  expect(page.asks).toBeUndefined()
  phone.said.set(2, `OPTIONS /stock HTTP/1.1\r\nUser-Agent: Web Karas/${page.secret}\r\n\r\n`)
  phone.connect({ port: 3100, id: 2 })
  await settle()
  expect(page.asks).toBe(3100)
  expect(phone.closed).toEqual([1, 2])
  expect(asked.length).toBe(1)
  expect(page.has(3100)).toBe(false)

  await page.allow(3100)
  expect(page.has(3100) && page.asks === undefined).toBe(true)
  expect(asked[1]!.params).toMatchObject({ port: 3100, secret: page.secret })
  page.close()
})

it('goes on without a port that nothing listens on, and asks once', async () => {
  const { computer: at } = computer([5173])
  const page = new OpenPage(at, 's', shop, () => {})
  await settle()
  phone.said.set(1, `GET / HTTP/1.1\r\nUser-Agent: Web Karas/${page.secret}\r\n\r\n`)
  phone.connect({ port: 8000, id: 1 })
  await settle()
  expect(page.asks).toBe(8000)
  await expect(page.allow(8000)).rejects.toThrow('nothing listens')
  expect(page.state).toEqual({ at: 'open', url: 'http://localhost:5173/' })
  phone.connect({ port: 8000, id: 1 })
  await settle()
  expect(page.asks).toBeUndefined()
  page.close()
})

it('goes on once a lost computer is there again', async () => {
  const { asked, computer: at } = computer([5173])
  const page = new OpenPage(at, 's', shop, () => {})
  await settle()
  asked[0]!.stream.onClose(true)
  expect(page.state).toMatchObject({ at: 'open', lost: true })
  await page.connect()
  expect(page.state).toEqual({ at: 'open', url: 'http://localhost:5173/' })
  expect(asked[1]!.params.secret).toBe(page.secret)
  page.close()
})

it('has a page of its own port on the phone if another app has that one', async () => {
  phone.taken.add(5173)
  const { computer: at } = computer([5173])
  const page = new OpenPage(at, 's', shop, () => {})
  await settle()
  expect(page.state).toMatchObject({ at: 'open', url: expect.stringMatching(/^http:\/\/localhost:4\d{4}\/$/) })
  page.close()
  expect(phone.listening.size).toBe(0)
})
