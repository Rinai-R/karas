import { record } from './control-protocol'
import { validateRemoteServer } from './server'

const cacheLifetime = 5 * 60_000
const maxRoutes = 64
type Route = { origin: string; discoveredAt: number; online: boolean }
// A reconnect can create a new control instance. Keep only addresses and public device IDs.
const routes = new Map<string, Route>()

function socketUrl(origin: string): string {
  return `${origin.replace(/^http/, 'ws')}/ws/v1/connect`
}

function gatewayOrigin(server: string, value: unknown): string {
  if (!record(value) || (value.lane !== 'standard' && value.lane !== 'pro')) {
    throw new Error('Invalid gateway lane')
  }
  const { lane, gatewayId, apiBaseUrl, deviceWsUrl } = value
  if (
    gatewayId !== undefined &&
    (lane !== 'standard' || typeof gatewayId !== 'string' || !gatewayId.trim())
  ) {
    throw new Error('Invalid gateway ID')
  }
  // A legacy standard route may omit endpoints only for the configured server.
  if (
    lane === 'standard' &&
    gatewayId === undefined &&
    deviceWsUrl === undefined &&
    (apiBaseUrl === undefined || apiBaseUrl === server)
  ) {
    return server
  }
  if (
    typeof apiBaseUrl !== 'string' ||
    validateRemoteServer(apiBaseUrl) !== apiBaseUrl ||
    apiBaseUrl.endsWith(':0') ||
    (apiBaseUrl !== server && !apiBaseUrl.startsWith('https://')) ||
    deviceWsUrl !== socketUrl(apiBaseUrl)
  ) {
    throw new Error('Invalid gateway endpoints')
  }
  return apiBaseUrl
}

export function createGateway(
  server: string,
  deviceId: string,
  hostId: string,
  discover: () => Promise<unknown>
) {
  const key = JSON.stringify([server, deviceId, hostId])
  let selected: Route | undefined

  async function gateway() {
    const now = Date.now()
    const cached = routes.get(key)
    if (cached && now >= cached.discoveredAt && now - cached.discoveredAt < cacheLifetime) {
      selected = cached
      const fastRetry = cached.online
      cached.online = false
      return { url: socketUrl(cached.origin), cached: fastRetry }
    }
    routes.delete(key)
    const value = await discover()
    // Unsupported routing is not a route assignment. Check again on the next connection.
    const origin = value === undefined ? server : gatewayOrigin(server, value)
    selected = { origin, discoveredAt: now, online: false }
    if (value !== undefined) {
      if (routes.size >= maxRoutes) {
        const oldest = routes.keys().next()
        if (!oldest.done) {
          routes.delete(oldest.value)
        }
      }
      routes.set(key, selected)
    }
    return { url: socketUrl(origin), cached: false }
  }

  function gatewayOnline(): void {
    if (selected) {
      selected.online = true
    }
  }

  function forgetGateway(): void {
    // A late close on an old socket must not invalidate a newer assignment.
    if (routes.get(key) === selected) {
      routes.delete(key)
    }
    selected = undefined
  }

  function turnOrigin(): string {
    if (!selected) {
      throw new Error('No gateway selected')
    }
    return selected.origin
  }

  return { gateway, gatewayOnline, forgetGateway, turnOrigin }
}
