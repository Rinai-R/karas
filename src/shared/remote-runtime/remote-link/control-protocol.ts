import { z } from 'zod'
import { lazyZodSchema } from '../../schema/lazy-zod-schema'
import type { RemotePath } from './contract'
import { uuidV7 } from './pairing-encoding'

export type Payload = Record<string, unknown>
export type SendControl = (type: string, payload: Payload) => void
export type Frame = { type: string; payload: Payload }
export const initialLimits = { maxControlFrameBytes: 65536, maxRelayFrameBytes: 1048576 }
const ackSchema = lazyZodSchema(() => {
  const positive = z.int().positive()
  const nonempty = z.string().min(1)
  return z.object({
    protocol: z.literal(1),
    serverVersion: nonempty,
    connectionSessionId: nonempty,
    heartbeatIntervalMs: positive.max(2147483647),
    maxControlFrameBytes: positive.max(initialLimits.maxControlFrameBytes),
    maxRelayFrameBytes: positive.max(initialLimits.maxRelayFrameBytes),
    capabilities: z.array(nonempty).optional(),
    webrtcEnabled: z.boolean().optional(),
    webrtcFallbackTimeoutMs: positive.max(2147483647).optional()
  })
})

export function transportOffer(webrtc: boolean) {
  const offered: RemotePath[] = webrtc ? ['p2p', 'turn', 'relay'] : ['relay']
  const capabilities = [
    ...offered.map((path) => `transport.${path}`),
    'transport.relay.attach',
    'transport.relay.resume.v1',
    ...(webrtc ? ['transport.webrtc.resume.v1'] : [])
  ]
  return { offered, capabilities }
}

export function negotiate(payload: Payload, offered: RemotePath[]) {
  const ack = ackSchema.parse(payload)
  const capabilities = ack.capabilities ?? ['transport.relay']
  if (new Set(capabilities).size !== capabilities.length) {
    throw new Error('Duplicate capability')
  }
  const paths = offered.filter(
    (path) =>
      capabilities.includes(`transport.${path}`) &&
      (path === 'relay' || ack.webrtcEnabled !== false)
  )
  if (!paths.length) {
    throw new Error('No shared transport')
  }
  return { ...ack, paths, timeout: Math.max(8000, ack.webrtcFallbackTimeoutMs ?? 0) }
}

export function record(value: unknown): value is Payload {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function checkSize(text: string, type: string, limits: typeof initialLimits): void {
  const max = type === 'relay' ? limits.maxRelayFrameBytes : limits.maxControlFrameBytes
  if (text.length > max || (text.length * 3 > max && new TextEncoder().encode(text).length > max)) {
    throw new Error('Oversized control frame')
  }
}

export function encodeFrame(type: string, payload: Payload, limits: typeof initialLimits): string {
  const text = JSON.stringify({ v: 1, id: uuidV7(), type, timestamp: Date.now(), payload })
  checkSize(text, type, limits)
  return text
}

// JSON.parse already checked syntax. Scan only object boundaries and quoted strings so
// duplicate keys, including escaped spellings, cannot shadow routing or identity fields.
function checkKeys(text: string): void {
  const stack: Set<string>[] = []
  const tokens = /[{}]|"[^"\\]*(?:\\.[^"\\]*)*"(\s*:)?/g
  let match: RegExpExecArray | null
  while ((match = tokens.exec(text)) !== null) {
    if (match[0] === '{') {
      stack.push(new Set())
    } else if (match[0] === '}') {
      stack.pop()
    } else if (match[1]) {
      const field = match[0].slice(0, -match[1].length)
      const key: string = field.includes('\\') ? JSON.parse(field) : field.slice(1, -1)
      const keys = stack.at(-1)
      if (!keys || keys.has(key)) {
        throw new Error('Duplicate frame field')
      }
      keys.add(key)
    }
  }
}

export function decodeFrame(text: string, limits: typeof initialLimits): Frame {
  if (text.length > Math.max(limits.maxControlFrameBytes, limits.maxRelayFrameBytes)) {
    throw new Error('Oversized frame')
  }
  const frame: unknown = JSON.parse(text)
  if (
    !record(frame) ||
    frame.v !== 1 ||
    typeof frame.id !== 'string' ||
    !frame.id ||
    typeof frame.timestamp !== 'number' ||
    !Number.isSafeInteger(frame.timestamp) ||
    frame.timestamp <= 0 ||
    typeof frame.type !== 'string' ||
    !record(frame.payload) ||
    Object.keys(frame).length !== 5
  ) {
    throw new Error('Invalid control frame')
  }
  checkSize(text, frame.type, limits)
  checkKeys(text)
  return { type: frame.type, payload: frame.payload }
}
