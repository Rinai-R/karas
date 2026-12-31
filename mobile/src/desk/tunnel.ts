import type { RemoteStream } from '../link/contract'
import type { Ports } from '../../modules/karas-ports'

// As in karas-core's `pages.rs`: what it does, its connection, and what belongs to it.
const OPEN = 1
const DATA = 2
const CLOSE = 3
const READ = 4
const HEADER = 5
/** The most bytes on their way to the computer for one connection. */
const WINDOW = 128 * 1024
/** How much is taken in before the computer hears of it. */
const TELL_AFTER = 32 * 1024

/** Why the computer ended a connection. */
export type Over = 'done' | 'nothing listens' | 'refused'
const OVER: Over[] = ['done', 'nothing listens', 'refused']

type Connection = {
  /** What was said to the web view so far, one piece after the other. */
  written: Promise<void>
  /** How much of it the computer hasn't heard of. */
  taken: number
  /** Bytes on their way to the computer, and who waits for fewer. */
  under: number
  room?: () => void
}

/** Carries what the web view asks at a port of the phone to the computer, all of it over one
 * stream. */
export class Tunnel {
  private connections = new Map<number, Connection>()
  private arrived = 0

  constructor(
    private readonly ports: Pick<Ports, 'read' | 'write' | 'close'>,
    private readonly stream: Pick<RemoteStream, 'send'>,
    private readonly ended: (why: Over) => void
  ) {}

  /** The web view connected. */
  open(id: number): void {
    const connection: Connection = { written: Promise.resolve(), taken: 0, under: 0 }
    this.connections.set(id, connection)
    void this.carry(id, connection)
  }

  /** What the computer says. */
  receive(message: Uint8Array): void {
    const view = new DataView(message.buffer, message.byteOffset, message.byteLength)
    const kind = view.getUint8(0)
    const id = view.getUint32(1)
    const connection = this.connections.get(id)
    if (kind === DATA) {
      const length = message.length - HEADER
      this.arrived += length
      if (this.arrived >= TELL_AFTER) {
        this.say(READ, 0, number(this.arrived))
        this.arrived = 0
      }
      if (connection) {
        // The packet it came in is used again.
        const bytes = message.slice(HEADER)
        connection.written = connection.written.then(() => this.write(id, connection, bytes))
      }
    } else if (kind === READ && connection) {
      connection.under -= view.getUint32(HEADER)
      connection.room?.()
    } else if (kind === CLOSE && connection) {
      const why = OVER[view.getUint8(HEADER)] ?? 'refused'
      void connection.written.then(() => this.drop(id))
      this.ended(why)
    }
  }

  /** The page is closed, or the computer is gone. */
  close(): void {
    ;[...this.connections.keys()].forEach((id) => this.drop(id))
  }

  private say(kind: number, id: number, data: Uint8Array = new Uint8Array(0)): void {
    const message = new Uint8Array(HEADER + data.length)
    message[0] = kind
    new DataView(message.buffer).setUint32(1, id)
    message.set(data, HEADER)
    try {
      this.stream.send(message)
    } catch {
      // The connection to the computer ended, which whoever has the stream is told.
    }
  }

  private async carry(id: number, connection: Connection): Promise<void> {
    let begun = false
    for (;;) {
      const bytes = await this.ports.read(id)
      if (this.connections.get(id) !== connection) {
        return
      }
      if (!bytes) {
        break
      }
      // A browser also connects ahead of time, and then asks nothing.
      if (!begun) {
        this.say(OPEN, id)
        begun = true
      }
      this.say(DATA, id, bytes)
      connection.under += bytes.length
      while (connection.under >= WINDOW) {
        await new Promise<void>((resolve) => (connection.room = resolve))
      }
    }
    if (begun) {
      this.say(CLOSE, id)
    }
    this.drop(id)
  }

  private async write(id: number, connection: Connection, bytes: Uint8Array): Promise<void> {
    if (this.connections.get(id) !== connection) {
      return
    }
    await this.ports.write(id, bytes)
    connection.taken += bytes.length
    if (connection.taken >= TELL_AFTER && this.connections.get(id) === connection) {
      this.say(READ, id, number(connection.taken))
      connection.taken = 0
    }
  }

  private drop(id: number): void {
    const connection = this.connections.get(id)
    if (connection) {
      this.connections.delete(id)
      connection.under = 0
      connection.room?.()
      this.ports.close(id)
    }
  }
}

function number(value: number): Uint8Array {
  const bytes = new Uint8Array(4)
  new DataView(bytes.buffer).setUint32(0, value)
  return bytes
}
