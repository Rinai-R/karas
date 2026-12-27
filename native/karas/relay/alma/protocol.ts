// Alma relayE2E from yetone/alma@236bf2a3123e3e25d2f0adc875e357172a795800 (MIT).
// The WebView build disables the optional node:zlib WebSocket extension.
export const RPC_PATH = '/karas/rpc'
export const PAIR_PATH = '/karas/pair'
export const SECRET = /^[A-Za-z0-9_-]{43}$/
export const INVITE_MS = 5 * 60_000

export function relayOrigin(value: string) {
  const url = new URL(value)
  const local = ['localhost', '127.0.0.1', '[::1]', '10.0.2.2'].includes(url.hostname)
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && local)) {
    throw new Error('Alma requires an HTTPS relay')
  }
  if (url.username || url.password || url.search || url.hash || url.pathname !== '/') {
    throw new Error('Enter the Alma relay origin without credentials, path or query')
  }
  return url.origin
}
