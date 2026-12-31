import { tr } from '../i18n'
import { forget, keep, load } from '../disk'
import { ports } from '../../modules/karas-ports'
import type { RemoteStream } from '../link/contract'
import { Lost, whyOf, type Answer, type Computer } from './computer'
import { nameOfPage, type PageLink } from './page-link'
import { Tunnel } from './tunnel'

export type PageState =
  | { at: 'opening' }
  /** `lost`: the computer is away right now, and what is shown is from before. */
  | { at: 'open'; url: string; lost?: boolean }
  | { at: 'failed'; why: string }

/** Ports development servers listen on by default, as in the desktop's `browser.rs`, and where Vite
 * says that something has changed. */
const USUAL = [3000, 3001, 4173, 4200, 4321, 5173, 5174, 8000, 8080, 8888, 24678]
/** How many ports of the session are watched besides. */
const MOST_WATCHED = 24

/** A port the page may talk to: its stream, and where the phone listens for it. */
type Way = { port: number | undefined; local: number; stream?: RemoteStream; tunnel?: Tunnel }

/** Tells the web view from other apps on the phone, for as long as the page is open. */
function newSecret(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16))
  return [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('')
}

/** A page of the computer that is open on the phone, with the ports it needs. All of them close with
 * it. */
export class OpenPage {
  readonly secret = newSecret()
  state: PageState = { at: 'opening' }
  /** Set if the last thing asked of the computer went nowhere, as nothing listens anymore. */
  silent = false
  /** A port the page asked something of that isn't open, until the user says what to do. */
  asks: number | undefined

  private readonly ways: Way[]
  /** Ports the phone listens on only to notice that the page needs them. They lead nowhere. */
  private readonly watched = new Set<number>()
  private readonly refused = new Set<number>()
  /** Connections to those that said nothing yet. */
  private readonly unknown = new Set<number>()
  private closed = false
  private connecting: Promise<void> | undefined
  private readonly connected = ports.addListener('connection', ({ port, id }) => {
    const way = this.ways.find((w) => w.local === port)
    if (way?.tunnel) {
      way.tunnel.open(id)
    } else if (this.watched.has(port)) {
      void this.notice(port, id)
    } else if (way) {
      ports.close(id)
    }
  })

  constructor(
    private readonly computer: Computer,
    private readonly session: string,
    private readonly page: PageLink,
    private readonly changed: () => void
  ) {
    this.ways = [{ port: 'port' in page ? page.port : undefined, local: 0 }]
    void this.connect()
  }

  /** Whether the page may go to this port of the computer. */
  has(port: number): boolean {
    return this.ways.some((way) => way.local === port)
  }

  /** Opens what isn't open: at first, after it failed, and once the computer is there again. */
  connect(): Promise<void> {
    this.connecting ??= this.reconnect().finally(() => (this.connecting = undefined))
    return this.connecting
  }

  private async reconnect(): Promise<void> {
    if (this.state.at === 'failed') {
      this.set({ at: 'opening' })
    }
    try {
      let url = this.state.at === 'open' ? this.state.url : ''
      for (const way of this.ways.filter((w) => !w.stream)) {
        const path = await this.open(way)
        if (way === this.ways[0]) {
          const { page } = this
          const [host, rest] = 'file' in page ? ['localhost', path + page.after] : [page.host, page.path]
          url = `http://${host}:${way.local}${rest}`
        }
      }
      // Before the page asks for anything.
      await this.watch()
      if (this.ways.every((way) => way.stream)) {
        this.set({ at: 'open', url })
      }
    } catch (error) {
      if (error instanceof Lost) {
        this.lost()
      } else if (!this.closed) {
        this.set({ at: 'failed', why: error instanceof Error ? error.message : String(error) })
      }
    }
  }

  /** Lets the page talk to another port as well. */
  async allow(port: number): Promise<void> {
    this.answer()
    if (this.has(port)) {
      return
    }
    const way: Way = { port, local: this.watched.has(port) ? port : 0 }
    await this.open(way)
    if (way.local !== port) {
      this.end(way)
      throw new Error(tr(`Another app on the phone uses port ${port}`, `手机上有别的应用占用了端口 ${port}`))
    }
    this.ways.push(way)
    this.watched.delete(port)
  }

  /** The user was asked about a port. If they don't want it, they aren't asked again. */
  answer(): void {
    if (this.asks !== undefined) {
      this.refused.add(this.asks)
      this.asks = undefined
      this.changed()
    }
  }

  close(): void {
    this.closed = true
    this.connected.remove()
    this.ways.forEach((way) => this.end(way))
    this.watched.forEach((port) => ports.unlisten(port))
    this.unknown.forEach((id) => ports.close(id))
  }

  /** A page fails without a word if it needs a port that isn't open. So the phone listens on those it
   * may need, and hears of it. */
  private async watch(): Promise<void> {
    const own = await this.computer
      .ask<{ ports: { port: number }[] }>('pages', { session: this.session })
      .then(({ ports }) => ports.slice(0, MOST_WATCHED).map(({ port }) => port))
      .catch((error: unknown) => {
        if (error instanceof Lost) {
          throw error
        }
        return []
      })
    const wanted = new Set([...own, ...USUAL])
    for (const port of wanted) {
      if (this.closed || this.has(port) || this.watched.has(port)) {
        continue
      }
      const local = await ports.listen(port)
      // Another app has it, or it was opened or closed meanwhile.
      if (local !== port || this.closed || this.has(port)) {
        ports.unlisten(local)
      } else {
        this.watched.add(port)
      }
    }
  }

  private async notice(port: number, id: number): Promise<void> {
    this.unknown.add(id)
    const said = await ports.read(id)
    this.unknown.delete(id)
    ports.close(id)
    // Any app on the phone can connect there.
    const isPage = !!said && String.fromCharCode(...said.subarray(0, 8192)).includes(` Karas/${this.secret}`)
    if (isPage && !this.closed && this.asks === undefined && !this.refused.has(port)) {
      this.asks = port
      this.changed()
    }
  }

  private end(way: Way): void {
    if (way.local) {
      ports.unlisten(way.local)
    }
    way.tunnel?.close()
    if (way.stream) {
      way.stream.onClose = () => {}
      way.stream.close()
    }
  }

  /** Gives the path of the page, if it is of a file. */
  private async open(way: Way): Promise<string | undefined> {
    const { page, session, secret } = this
    const what = way.port === undefined && 'file' in page ? { file: page.file } : { port: way.port }
    const path = await new Promise<string | undefined>((resolve, reject) => {
      let refused = false
      const stream = this.computer.open('page', { session, secret, ...what })
      way.stream = stream
      way.tunnel = new Tunnel(ports, stream, (why) => {
        this.silent = why === 'nothing listens'
      })
      stream.onData = (data) => {
        if (typeof data !== 'string') {
          return way.tunnel?.receive(data)
        }
        const answer = JSON.parse(data) as Answer
        if (answer.error) {
          refused = true
          reject(new Error(whyOf(answer.error, answer.zh)))
        } else {
          const { path } = answer.ok as { path?: string }
          resolve(path)
        }
      }
      stream.onClose = () => {
        way.tunnel?.close()
        way.tunnel = undefined
        way.stream = undefined
        reject(new Lost())
        // The page does without one that it was refused.
        if (!refused) {
          this.lost()
        }
      }
    })
    if (!way.local && !this.closed) {
      way.local = await ports.listen(way.port ?? 0)
    }
    if (this.closed) {
      this.end(way)
    }
    return path
  }

  /** What is shown stays, and goes on once the computer is there again. */
  private lost(): void {
    if (this.closed || this.state.at === 'failed') {
      return
    }
    this.set(this.state.at === 'open' ? { ...this.state, lost: true } : { at: 'opening' })
  }

  private set(state: PageState): void {
    if (!this.closed) {
      this.state = state
      this.changed()
    }
  }
}

/** A page that was opened before. */
export type Opened = { address: string; folder: string; title: string }

const MOST = 40
const fileOf = (computer: string): string => `pages-${computer}`

/** Those of a session's folder, the last one first. */
export const openedBefore = (computer: string, folder: string): Opened[] =>
  (load<Opened[]>(fileOf(computer)) ?? []).filter((page) => page.folder === folder)

export function keepOpened(computer: string, folder: string, page: PageLink, title: string): void {
  const address = nameOfPage(page)
  const others = (load<Opened[]>(fileOf(computer)) ?? []).filter((p) => p.address !== address || p.folder !== folder)
  keep(fileOf(computer), [{ address, folder, title }, ...others].slice(0, MOST))
}

export const forgetOpened = (computer: string): void => forget(fileOf(computer))
