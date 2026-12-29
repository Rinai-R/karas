import { record } from './control-protocol'

// A proxy may issue its own 401 or 403. Only a definitive device authorization
// error may trigger rotation or invalidate a binding. Never surface server text.
export function restAuthCode(status: number, value: unknown) {
  if ((status !== 401 && status !== 403) || !record(value) || !record(value.error)) {
    return undefined
  }
  const { code, message, requestId, retryable, details } = value.error
  if (
    (code !== 'AUTH_INVALID' && code !== 'TOKEN_EXPIRED' && code !== 'DEVICE_REVOKED') ||
    typeof message !== 'string' ||
    !message.trim() ||
    typeof requestId !== 'string' ||
    !requestId.trim() ||
    retryable !== false ||
    (details !== undefined && !record(details))
  ) {
    return undefined
  }
  return code
}

export function redirected(response: Response, url: string): boolean {
  return response.redirected || (!!response.url && response.url !== url)
}

// Undefined is never valid JSON. Treat malformed and oversized bodies alike,
// including when deciding whether an authorization refusal is trustworthy.
export async function readRestBody(response: Response, limit: number): Promise<unknown> {
  if (Number(response.headers.get('content-length')) > limit) {
    return undefined
  }
  // Native fetch may only expose text(). Bound the stream before buffering when available.
  const reader = response.body?.getReader?.()
  let text = ''
  if (reader) {
    const decoder = new TextDecoder()
    let size = 0
    try {
      for (;;) {
        const { done, value } = await reader.read()
        if (done) {
          break
        }
        size += value.length
        if (size > limit) {
          return undefined
        }
        text += decoder.decode(value, { stream: true })
      }
      text += decoder.decode()
    } finally {
      reader.releaseLock()
    }
  } else {
    text = await response.text()
    if (
      text.length > limit ||
      (text.length * 3 > limit && new TextEncoder().encode(text).length > limit)
    ) {
      return undefined
    }
  }
  try {
    const value: unknown = JSON.parse(text)
    return value
  } catch (error) {
    if (error instanceof SyntaxError) {
      return undefined
    }
    throw error
  }
}
