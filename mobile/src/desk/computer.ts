import { tr } from '../i18n'
import { openRemoteControl } from '../link/control'
import type { RemoteBinding, RemoteControlSocket, RemoteLink, RemoteStream } from '../link/contract'
import { openDirect } from '../link/direct'
import { createRemoteStreams } from '../link/streams'
import { pieces, type Picked } from './files'
import type { Home } from './types'

export type Reach = 'connecting' | 'online' | 'offline' | 'over'

/** An error may also be told in Chinese. */
export type Answer = { ok?: unknown; error?: string; zh?: string }

export const whyOf = (error: string, zh = error): string => tr(error, zh)

/** A request that goes on: it is made again whenever the computer is connected again. */
type Follow = {
  method: string
  params: () => object
  on: (value: never) => void
  failed: (why: string) => void
  stream?: RemoteStream
}

export type Following = { say(value: object): void; close(): void }

/** How long it waits at most to connect again: someone looks at it, or it only saves power. */
const LONGEST_WAIT = { inFront: 5000, behind: 30_000 }
/** The computer has to answer the first request within this, or the way to it is broken. */
const GREET_WITHIN = 12_000
/** How long only the way without the relay is tried, if there may be one, and how long it may take
 * then, or once the computer has told of a new one. */
const HEAD_START = 600
const TRY_WITHIN = 5000
const TRY_NEW_WITHIN = 1500
/** How long the computer may take to show that it is still there. */
const STILL_THERE_WITHIN = 5000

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

/** What a computer tells the rest of the app. */
type Ties = {
  keep: (binding: RemoteBinding) => Promise<void>
  keepNear: (addresses: string[]) => void
  changed: () => void
  news: (before: Home, now: Home) => void
}

/** A paired computer, kept connected as long as the app is in front or stays connected. */
export class Computer {
  reach: Reach = 'connecting'
  home: Home | undefined
  /** Whether it keeps the messages that wait. An older one only has them while the phone waits. */
  queues = false
  /** Whether it draws formulas and diagrams, which an older one doesn't. */
  draws = false
  /** How it is connected, or was last. */
  way: 'direct' | 'relay' = 'relay'
  /** Whether the app is what one looks at. */
  inFront = true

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
    /** Where it can be reached on the same network, as it said last. */
    public near: string[],
    private readonly on: Ties
  ) {
    this.follow<Home>('home', () => ({}), (home) => {
      const before = this.home
      this.home = home
      if (before) {
        on.news(before, home)
      }
      on.changed()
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

  /** Makes sure that it still answers. While the phone slept the connection may have broken without
   * a word. */
  check(): void {
    const { streams } = this
    if (this.reach !== 'online' || !streams) {
      return this.wake()
    }
    const silent = setTimeout(() => this.streams === streams && this.reconnect(), STILL_THERE_WITHIN)
    const answered = (): void => clearTimeout(silent)
    this.ask('hello', { name: this.phone }).then(answered, answered)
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

  /** Asks once. `on` hears what comes before the last answer, and `more` follows the request. With
   * `on` nothing counts as the last answer if the connection ends there. `onBytes` gets the bytes
   * that follow an answer. */
  ask<T = unknown>(
    method: string,
    params: object = {},
    on?: (value: T) => void,
    more: Uint8Array[] = [],
    onBytes?: (piece: Uint8Array) => void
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
        if (typeof data !== 'string') {
          return onBytes?.(data)
        }
        last = JSON.parse(data) as Answer
        if (last.ok !== undefined) {
          on?.(last.ok as T)
        }
      }
      stream.onClose = (cut) => {
        if (!last || (cut && on)) {
          reject(new Lost())
        } else if (last.error) {
          reject(new Error(whyOf(last.error, last.zh)))
        } else {
          resolve(last.ok as T)
        }
      }
      stream.send(JSON.stringify({ method, params }))
      more.forEach((piece) => stream.send(piece))
    })
  }

  /** Asks for something that goes on in bytes, which whoever asks reads. */
  open(method: string, params: object): RemoteStream {
    let stream: RemoteStream | undefined
    try {
      stream = this.reach === 'online' ? this.streams?.open() : undefined
    } catch {
      // Too many at once, or the connection ended just now.
    }
    if (!stream) {
      throw new Lost()
    }
    stream.send(JSON.stringify({ method, params }))
    return stream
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
      this.on.changed()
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
    let over = false
    const ways = new Set<() => void>()
    const hangUp = (): void => {
      over = true
      clearTimeout(later)
      ways.forEach((end) => end())
      ways.clear()
    }
    this.hangUp = hangUp
    const lost = (reason: string): void => {
      if (over) {
        return
      }
      hangUp()
      this.drop()
      if (reason === 'AUTH_INVALID' || reason === 'DEVICE_REVOKED') {
        return this.set('over')
      }
      this.set('offline')
      if (this.awake) {
        const wait = Math.min(this.inFront ? LONGEST_WAIT.inFront : LONGEST_WAIT.behind, 1000 * 2 ** this.tries++)
        this.retry = setTimeout(() => this.dial(), wait * (0.7 + Math.random() * 0.3))
      }
    }

    /** The first link there is counts. The other way to it is given up. */
    const met = (link: RemoteLink, tried: string[]): void => {
      if (over || this.streams) {
        return link.close()
      }
      clearTimeout(later)
      const mine = () => link.close()
      ways.forEach((end) => end !== ends.get(link.path) && end())
      ways.add(mine)
      const streams = createRemoteStreams(link, () => this.streams === streams && lost('LINK_CLOSED'))
      this.streams = streams
      this.greeting = setTimeout(() => lost('NO_ANSWER'), GREET_WITHIN)
      this.ask<{ direct?: string[]; queue?: boolean; draws?: boolean }>('hello', { name: this.phone }).then(
        ({ direct = [], queue = false, draws = false }) => {
          clearTimeout(this.greeting)
          this.queues = queue
          this.draws = draws
          if (over) {
            return
          }
          if (direct.join() !== this.near.join()) {
            this.near = direct
            this.on.keepNear(direct)
          }
          const greeted = (): void => {
            this.way = link.path === 'direct' ? 'direct' : 'relay'
            this.tries = 0
            this.set('online')
            this.follows.forEach((follow) => this.begin(follow))
          }
          if (link.path === 'direct' || direct.every((address) => tried.includes(address))) {
            return greeted()
          }
          // Only now it is known where it is. Nothing goes over the relay yet, so nothing is lost.
          near(direct, TRY_NEW_WITHIN, greeted, () => {
            this.streams = undefined
            ends.get('relay')?.()
            streams.close()
          })
        },
        () => lost('NO_ANSWER')
      )
    }

    const ends = new Map<RemoteLink['path'], () => void>()
    let trying = false
    /** Why the relay leads nowhere, while there may still be a way without it. */
    let blocked: string | undefined
    const near = (addresses: string[], within: number, failed: () => void, found = () => {}): void => {
      const end = openDirect({
        binding: this.binding,
        addresses,
        within,
        socket: connect,
        onLink: (link) => {
          found()
          met(link, addresses)
        },
        onFail: () => {
          trying = false
          if (!over) {
            failed()
          }
        }
      })
      trying = true
      ends.set('direct', end)
      ways.add(end)
    }
    const far = (): void => {
      clearTimeout(later)
      if (over || ends.has('relay')) {
        return
      }
      const end = openRemoteControl({
        role: 'client',
        binding: this.binding,
        socket: connect,
        saveTokens: async (tokens) => {
          this.binding.tokens = tokens
          await this.on.keep(this.binding)
        },
        onClose: (reason) => {
          if (trying && !this.streams) {
            blocked = reason
          } else {
            lost(reason)
          }
        },
        onLink: (link) => met(link, this.near)
      })
      ends.set('relay', end)
      ways.add(end)
    }
    const later = setTimeout(far, this.near.length ? HEAD_START : 0)
    if (this.near.length) {
      near(this.near, TRY_WITHIN, () => (blocked ? lost(blocked) : far()))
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
        follow.failed(whyOf(answer.error, answer.zh))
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
