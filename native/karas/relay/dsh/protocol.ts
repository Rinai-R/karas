import { z } from 'zod'
import { decodeBase64Url, validateRemoteServer, type RemoteBinding, type RemoteInvite } from '#remote-link'

const key = z.string().regex(/^[A-Za-z0-9_-]{42}[AEIMQUYcgkosw048]$/)
const peer = z.object({ deviceId: z.union([z.uuid(), z.ulid()]), identityKey: key })
const timestamp = z.int().positive()
const token = z.string().min(16).max(8192)
const credentials = z.object({
  server: z.string(),
  local: peer.extend({ privateKey: key }),
  peer,
  tokens: z.object({
    accessToken: token, accessTokenExpiresAt: timestamp,
    refreshToken: token, refreshTokenExpiresAt: timestamp
  })
})
const invitation = z.object({ server: z.string(), host: peer, ticket: key, expiresAt: timestamp })

export function readBinding(input: unknown): RemoteBinding {
  const binding = credentials.safeParse(input)
  if (!binding.success || validateRemoteServer(binding.data.server) !== binding.data.server) {
    throw new Error('Invalid DSH credentials')
  }
  return binding.data
}

export function readInvitation(ticket: string): RemoteInvite {
  try {
    if (ticket.length <= 4096) {
      const bytes = decodeBase64Url(ticket.trim())
      const parsed = invitation.safeParse(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)))
      if (parsed.success) {
        const invite = parsed.data
        invite.server = validateRemoteServer(invite.server)
        return invite
      }
    }
  } catch { /* Never expose an invitation fragment through a parser diagnostic. */ }
  throw new Error('Invalid DSH invitation. Use HTTPS or a local loopback server.')
}

export const rpcRequest = z.object({ method: z.string().min(1), params: z.unknown().optional() })
export const rpcResponse = z.discriminatedUnion('ok', [
  z.object({ ok: z.literal(true), value: z.unknown().optional() }),
  z.object({ ok: z.literal(false), error: z.string() })
])
