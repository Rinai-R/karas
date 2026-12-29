const MAX_URL_CHARACTERS = 2048

/** Use TLS except for a loopback test server. Never send proofs to a path or a URL with user info. */
export function validateRemoteServer(input: string): string {
  const value = input.trim().replace(/\/$/, '')
  if (
    value.length > MAX_URL_CHARACTERS ||
    !/^https?:\/\/[^\s\\/?#@]+$/i.test(value)
  ) {
    throw new Error('INVALID_REMOTE_SERVER')
  }
  const url = new URL(value)
  if (url.protocol !== 'https:' && !['localhost', '127.0.0.1', '[::1]'].includes(url.hostname)) {
    throw new Error('INVALID_REMOTE_SERVER')
  }
  return url.origin
}
