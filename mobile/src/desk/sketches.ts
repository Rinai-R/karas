import { sha256 } from '@noble/hashes/sha256'
import { bytesToHex } from '@noble/hashes/utils'
import type { Picture, Sketch } from './types'

/** As the computer takes at most. */
const LONGEST = 20_000

/** What a formula or a diagram is asked for and kept as, or nothing if it is too long to draw. */
export function sketchOf(sketch: Sketch): Picture | undefined {
  if (!sketch.source.trim() || sketch.source.length > LONGEST) {
    return undefined
  }
  const { kind, source, dark, ink, ground, size, scale } = sketch
  const is = new TextEncoder().encode(JSON.stringify([kind, source, dark, ink, ground, size, scale]))
  return { id: bytesToHex(sha256(is)).slice(0, 32), src: null, width: null, height: null, sketch }
}
