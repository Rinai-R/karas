import type { RemoteControlSocket } from '#remote-link'

const platform = globalThis as typeof globalThis & {
  karasFetch?: typeof fetch
  KarasWebSocket?: typeof WebSocket
}

// Keep 127.0.0.1 intact for adb reverse. Android emulators reach the host via 10.0.2.2.
function endpoint(url: string): string {
  if (/Android/i.test(globalThis.navigator?.userAgent ?? '')) {
    return url.replace(/^(http|ws):\/\/localhost(?=[:/])/, '$1://10.0.2.2')
  }
  return url
}

export async function relayFetch(url: string, init: RequestInit): Promise<Response> {
  const target = endpoint(url)
  const response = await (platform.karasFetch ?? fetch)(target, init)
  // Preserve the shared client's strict redirect check when using the emulator alias.
  if (url !== target && response.url === target && !response.redirected) {
    return new Response(response.body, { status: response.status, headers: response.headers })
  }
  return response
}

export function socket(url: string): RemoteControlSocket {
  const Socket = platform.KarasWebSocket ?? platform.WebSocket
  const ws = new Socket(endpoint(url))
  const control: RemoteControlSocket = {
    send(text) {
      if (ws.readyState !== 1) throw new Error('DSH socket unavailable')
      ws.send(text)
    },
    close() {
      ws.close()
    },
    onOpen: () => ws.close(),
    onText: () => ws.close(),
    onClose: () => ws.close()
  }
  ws.onopen = () => control.onOpen()
  ws.onmessage = ({ data }) => {
    if (typeof data === 'string') control.onText(data)
    else ws.close()
  }
  ws.onclose = ({ code, reason }) => control.onClose(code, reason)
  ws.onerror = () => ws.close()
  return control
}
