import { expect, it } from 'vitest'
import { Tunnel, type Over } from './tunnel'

const [OPEN, DATA, CLOSE, READ] = [1, 2, 3, 4]
const PIECE = 32 * 1024

/** Lets all promises that can go on do so. No time passes. */
const settle = (): Promise<void> => new Promise((resolve) => setImmediate(resolve))

function message(kind: number, id: number, data: Uint8Array = new Uint8Array(0)): Uint8Array {
  const bytes = new Uint8Array(5 + data.length)
  bytes[0] = kind
  new DataView(bytes.buffer).setUint32(1, id)
  bytes.set(data, 5)
  return bytes
}

const count = (value: number): Uint8Array => message(0, value).slice(1, 5)

/** A phone whose web view says what it is told to, and takes what it gets when it is told to. */
function phone() {
  const sent: { kind: number; id: number; length: number; value: number }[] = []
  const asks = new Map<number, (bytes: Uint8Array | null) => void>()
  const takes: (() => void)[] = []
  const written: [number, number][] = []
  const closed: number[] = []
  const over: Over[] = []
  const tunnel = new Tunnel(
    {
      read: (id) => new Promise((resolve) => asks.set(id, resolve)),
      write: (id, bytes) =>
        new Promise((resolve) => {
          written.push([id, bytes.length])
          takes.push(resolve)
        }),
      close: (id) => void closed.push(id)
    },
    {
      send(packet) {
        const bytes = packet as Uint8Array
        const view = new DataView(bytes.buffer)
        const value = bytes.length === 9 ? view.getUint32(5) : 0
        sent.push({ kind: bytes[0]!, id: view.getUint32(1), length: bytes.length - 5, value })
      }
    },
    (why) => over.push(why)
  )
  const says = async (id: number, length: number | null): Promise<void> => {
    asks.get(id)!(length === null ? null : new Uint8Array(length))
    await settle()
  }
  return { tunnel, sent, says, takes, written, closed, over, reads: asks }
}

it('says nothing of a connection that asks nothing', async () => {
  const { tunnel, sent, says, closed } = phone()
  tunnel.open(1)
  await says(1, null)
  expect(sent).toEqual([])
  expect(closed).toEqual([1])
})

it('has no more on its way to the computer than that takes in', async () => {
  const { tunnel, sent, says, reads } = phone()
  tunnel.open(7)
  for (let at = 0; at < 4; at++) {
    await says(7, PIECE)
  }
  expect(sent.map(({ kind }) => kind)).toEqual([OPEN, DATA, DATA, DATA, DATA])
  const waits = reads.get(7)
  await settle()
  expect(reads.get(7)).toBe(waits)
  tunnel.receive(message(READ, 7, count(PIECE)))
  await settle()
  expect(reads.get(7)).not.toBe(waits)
})

it('tells what arrived at once, and what was read only once it was', async () => {
  const { tunnel, sent, takes, written } = phone()
  tunnel.open(1)
  tunnel.receive(message(DATA, 1, new Uint8Array(PIECE)))
  tunnel.receive(message(DATA, 1, new Uint8Array(10)))
  await settle()
  expect(sent).toEqual([{ kind: READ, id: 0, length: 4, value: PIECE }])
  // One piece after the other, as they are inflated in turn.
  expect(written).toEqual([[1, PIECE]])
  takes.shift()!()
  await settle()
  expect(sent.at(-1)).toEqual({ kind: READ, id: 1, length: 4, value: PIECE })
  expect(written).toEqual([[1, PIECE], [1, 10]])
})

it('lets the web view have all of an answer before its connection ends', async () => {
  const { tunnel, takes, closed, over } = phone()
  tunnel.open(1)
  tunnel.receive(message(DATA, 1, new Uint8Array(10)))
  tunnel.receive(message(CLOSE, 1, new Uint8Array([0])))
  await settle()
  expect(closed).toEqual([])
  takes.shift()!()
  await settle()
  expect(closed).toEqual([1])
  tunnel.open(2)
  tunnel.receive(message(CLOSE, 2, new Uint8Array([1])))
  expect(over).toEqual(['done', 'nothing listens'])
})

it('ends all connections with the page, also one that waits', async () => {
  const { tunnel, says, closed, sent } = phone()
  tunnel.open(1)
  tunnel.open(2)
  for (let at = 0; at < 4; at++) {
    await says(1, PIECE)
  }
  tunnel.close()
  expect(closed.sort()).toEqual([1, 2])
  const before = sent.length
  tunnel.receive(message(DATA, 1, new Uint8Array(10)))
  await settle()
  expect(sent.length).toBe(before)
})
