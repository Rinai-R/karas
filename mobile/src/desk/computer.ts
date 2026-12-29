import { openRemoteControl } from '../link/control'
import type { RemoteBinding, RemoteControlSocket, RemoteStream } from '../link/contract'
import { createRemoteStreams } from '../link/streams'
import { pieces, type Picked } from './files'
import type { Home } from './types'

export type Reach = 'connecting' | 'online' | 'offline' | 'over'

type Answer = { ok?: unknown; error?: string }

/** A request that goes on: it is made again whenever the computer is connected again. */
type Follow = {
  method: string
  params: () => object
  on: (value: never) => void
  failed: (why: string) => void
  stream?: RemoteStream
}

export type Following = { say(value: object): void; close(): void }

const LONGEST_WAIT = 30_000
/** The computer has to answer the first request within this, or the way to it is broken. */
const GREET_WITHIN = 12_000

export class Lost extends Error {
  constructor() {
    super('the computer is gone')
  }
}

function connect(url: string): RemoteControlSocket {
  const socket = new WebSocket(url)
  const ends: RemoteControlSocket = {
    send: (text) => socket.send(text),
    close: () => socket.close(),
    onOpen: () => {},
    onText: () => {},
    onClose: () => {}
  }
  socket.onopen = () => ends.onOpen()
  socket.onmessage = (event) => ends.onText(event.data as string)
  socket.onclose = (event) => ends.onClose(event.code, event.reason)
  return ends
}

/** A paired computer, kept connected as long as the app is in front. */
export class Computer {
  reach: Reach = 'connecting'
  home: Home | undefined

  private streams: ReturnType<typeof createRemoteStreams> | undefined
  private hangUp: (() => void) | undefined
  private retry: ReturnType<typeof setTimeout> | undefined
  private greeting: ReturnType<typeof setTimeout> | undefined
  private tries = 0
  private awake = false
  private follows = new Set<Follow>()

  constructor(
    readonly binding: RemoteBinding,
    private readonly phone: string,
    private readonly keep: (binding: RemoteBinding) => Promise<void>,
    private readonly changed: () => void
  ) {
    this.follow<Home>('home', () => ({}), (home) => {
      this.home = home
      this.changed()
    })
  }

  get id(): string {
    return this.binding.peer.deviceId
  }

  /** Connects, or connects right now instead of later. */
  wake(): void {
    this.awake = true
    if (this.reach !== 'online' && this.reach !== 'over' && !this.hangUp) {
      this.tries = 0
      this.dial()
    }
  }

  sleep(): void {
    this.awake = false
    this.drop()
    this.set('connecting')
  }

  reconnect(): void {
    this.drop()
    this.set('connecting')
    this.wake()
  }

  follow<T>(
    method: string,
    params: () => object,
    on: (value: T) => void,
    failed: (why: string) => void = () => {}
  ): Following {
    const follow: Follow = { method, params, on: on as Follow['on'], failed }
    this.follows.add(follow)
    this.begin(follow)
    return {
      say: (value) => follow.stream?.send(JSON.stringify(value)),
      close: () => {
        this.follows.delete(follow)
        follow.stream?.close()
      }
    }
  }

  /** Asks once. `on` hears what comes before the last answer, and `more` follows the request. */
  ask<T = unknown>(
    method: string,
    params: object = {},
    on?: (value: T) => void,
    more: Uint8Array[] = []
  ): Promise<T> {
    return new Promise((resolve, reject) => {
      let stream: RemoteStream | undefined
      try {
        stream = this.streams?.open()
      } catch {
        // The connection ended just now.
      }
      if (!stream) {
        return reject(new Lost())
      }
      let last: Answer | undefined
      stream.onData = (data) => {
        last = JSON.parse(data as string) as Answer
        if (last.ok !== undefined) {
          on?.(last.ok as T)
        }
      }
      stream.onClose = () => {
        if (!last) {
          reject(new Lost())
        } else if (last.error) {
          reject(new Error(last.error))
        } else {
          resolve(last.ok as T)
        }
      }
      stream.send(JSON.stringify({ method, params }))
      more.forEach((piece) => stream.send(piece))
    })
  }

  /** Puts a file beside a session, and gives its path there. */
  async put(session: string, file: Picked): Promise<string> {
    const { size, pieces: cut } = await pieces(file)
    const params = { session, name: file.name, size }
    return (await this.ask<{ path: string }>('put', params, undefined, cut)).path
  }

  private set(reach: Reach): void {
    if (this.reach !== reach) {
      this.reach = reach
      this.changed()
    }
  }

  private drop(): void {
    clearTimeout(this.retry)
    clearTimeout(this.greeting)
    this.retry = undefined
    const hangUp = this.hangUp
    this.hangUp = undefined
    const streams = this.streams
    this.streams = undefined
    hangUp?.()
    streams?.close()
  }

  private dial(): void {
    clearTimeout(this.retry)
    const current = {}
    let mine: object | undefined = current
    const lost = (reason: string): void => {
      if (!mine) {
        return
      }
      mine = undefined
      this.drop()
      if (reason === 'AUTH_INVALID' || reason === 'DEVICE_REVOKED') {
        return this.set('over')
      }
      this.set('offline')
      if (this.awake) {
        const wait = Math.min(LONGEST_WAIT, 1000 * 2 ** this.tries++)
        this.retry = setTimeout(() => this.dial(), wait * (0.7 + Math.random() * 0.3))
      }
    }
    const hangUp = openRemoteControl({
      role: 'client',
      binding: this.binding,
      socket: connect,
      saveTokens: async (tokens) => {
        this.binding.tokens = tokens
        await this.keep(this.binding)
      },
      onClose: lost,
      onLink: (link) => {
        this.streams = createRemoteStreams(link, () => lost('LINK_CLOSED'))
        this.greeting = setTimeout(() => lost('NO_ANSWER'), GREET_WITHIN)
        this.ask('hello', { name: this.phone }).then(
          () => {
            clearTimeout(this.greeting)
            this.tries = 0
            this.set('online')
            this.follows.forEach((follow) => this.begin(follow))
          },
          () => lost('NO_ANSWER')
        )
      }
    })
    this.hangUp = () => {
      mine = undefined
      hangUp()
    }
  }

  private begin(follow: Follow): void {
    if (!this.streams || this.reach !== 'online') {
      return
    }
    let stream: RemoteStream
    try {
      stream = this.streams.open()
    } catch {
      // Too many at once, or the connection ended just now, and all of them are made again.
      return follow.failed('busy')
    }
    follow.stream = stream
    stream.onData = (data) => {
      const answer = JSON.parse(data as string) as Answer
      if (answer.error) {
        follow.failed(answer.error)
      } else {
        follow.on(answer.ok as never)
      }
    }
    stream.onClose = () => {
      if (follow.stream === stream) {
        follow.stream = undefined
      }
    }
    stream.send(JSON.stringify({ method: follow.method, params: follow.params() }))
  }
}
