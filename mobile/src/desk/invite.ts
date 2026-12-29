import { z } from 'zod'
import type { RemoteInvite } from '../link/contract'
import { decodeBase64Url } from '../link/pairing-encoding'

const shape = z.object({
  server: z.string(),
  ticket: z.string(),
  host: z.object({ deviceId: z.string(), identityKey: z.string() }),
  expiresAt: z.number()
})

/** What the code on the computer's screen says, or nothing if it is no such code. */
export function readInvite(code: string): RemoteInvite | undefined {
  try {
    const text = new TextDecoder().decode(decodeBase64Url(code.trim()))
    return shape.parse(JSON.parse(text))
  } catch {
    return undefined
  }
}
