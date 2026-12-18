import * as z from 'zod'
import { lazyZodSchema } from '../../shared/schema/lazy-zod-schema'
import { DEFAULT_REMOTE_SERVER } from '../../shared/remote-runtime/remote-link/contract'
import type { RemoteCommand, RemoteStatus } from '../../shared/remote-runtime/remote-link/desktop'
import { validateRemoteServer } from '../../shared/remote-runtime/remote-link/server'
import { confirmHostOffer } from '../../shared/remote-runtime/remote-link/pairing'
import { isExpiredPairingOffer } from '../runtime/rpc/server/pairing/device-entry'
import type { OrcaRuntimeRpcServer } from '../runtime/rpc/server/runtime-rpc'
import type { PairingOfferServer } from '../runtime/rpc/server/pairing/pairing-offer-requests'
import type { RemoteHostStorage, SavedRemoteHost } from './storage'
import { connectRemoteHost } from './connection'
import { cancelRemoteOffer, newRemoteOffer, type PendingOffer } from './offer'

const commands = lazyZodSchema(() =>
  z.discriminatedUnion('type', [
    z.strictObject({ type: z.literal('status') }),
    z.strictObject({ type: z.literal('start'), server: z.string().max(2048) }),
    z.strictObject({ type: z.literal('confirm'), code: z.string().max(32) }),
    z.strictObject({ type: z.literal('cancel') }),
    z.strictObject({ type: z.literal('disconnect') })
  ])
)

export type RemoteHost = {
  command(input: unknown): Promise<RemoteStatus>
  devicesChanged(): void
  stop(): void
}

export function createRemoteHost(
  rpc: PairingOfferServer &
    Pick<
      OrcaRuntimeRpcServer,
      | 'getDeviceRegistry'
      | 'getMobileSocketWiring'
      | 'getWebSocketEndpoint'
      | 'discardPendingMobilePairingDevice'
    >,
  storage: RemoteHostStorage
): RemoteHost {
  let status: RemoteStatus = { state: 'idle', server: DEFAULT_REMOTE_SERVER }
  let stopped = false
  let operation: AbortController | undefined
  let pending: PendingOffer | undefined
  let deviceId: string | undefined
  let disconnect: (() => void) | undefined
  let deadline: ReturnType<typeof setTimeout> | undefined

  function fail(error: string): void {
    status = { state: 'error', server: status.server, error }
  }

  function cancel(): void {
    operation?.abort()
    operation = undefined
    clearTimeout(deadline)
    if (pending) {
      cancelRemoteOffer(pending.offer)
      rpc.discardPendingMobilePairingDevice(pending.deviceId)
      pending = undefined
    }
  }

  function release(): void {
    cancel()
    disconnect?.()
    disconnect = undefined
    deviceId = undefined
    status = { state: 'idle', server: status.server }
  }

  async function forget(reason?: string): Promise<void> {
    const id = deviceId
    release()
    if (id) {
      rpc.discardPendingMobilePairingDevice(id)
    }
    if (reason) {
      fail(reason)
    }
    try {
      await storage.clear()
    } catch (error) {
      if (!(error instanceof Error)) {
        throw error
      }
      fail('storage')
    }
  }

  function validDevice(id: string): boolean {
    const registry = rpc.getDeviceRegistry()
    const row = registry?.listDevices({ fresh: true }).find((device) => device.deviceId === id)
    return row?.scope === 'mobile' && !row.parentDeviceId && !isExpiredPairingOffer(row, Date.now())
  }

  function devicesChanged(): void {
    if (stopped) {
      return
    }
    if (deviceId && !validDevice(deviceId)) {
      void forget('disconnected')
    }
    if (pending && (pending.status.expiresAt <= Date.now() || !validDevice(pending.deviceId))) {
      cancel()
      fail('expired')
    }
  }

  function connect(saved: SavedRemoteHost): void {
    deviceId = saved.deviceId
    const server = saved.binding.server
    status = { state: 'connecting', server }
    if (!validDevice(deviceId)) {
      void forget('disconnected')
      return
    }
    const row = rpc.getDeviceRegistry()?.getDevice(deviceId)
    if (row?.lastSeenAt === 0 && row.offerExpiresAt) {
      deadline = setTimeout(devicesChanged, row.offerExpiresAt - Date.now())
    }
    disconnect = connectRemoteHost(saved, storage, {
      endpoint() {
        devicesChanged()
        return deviceId === saved.deviceId ? rpc.getWebSocketEndpoint() : null
      },
      changed(state, path) {
        status = { state, server, path }
      },
      failed: (reason) => {
        void forget(reason)
      }
    })
  }

  async function start(input: string): Promise<void> {
    if (deviceId || operation || pending) {
      return
    }
    let server: string
    try {
      server = validateRemoteServer(input)
    } catch (error) {
      if (!(error instanceof Error)) {
        throw error
      }
      return fail('unavailable')
    }
    status = { state: 'pairing', server }
    const controller = new AbortController()
    operation = controller
    let available = false
    try {
      await storage.checkAvailable?.()
      if (operation !== controller) {
        return
      }
      available = true
      const next = await newRemoteOffer(rpc, server, controller.signal)
      if (operation !== controller) {
        cancelRemoteOffer(next.offer)
        rpc.discardPendingMobilePairingDevice(next.deviceId)
        return
      }
      pending = next
      status = next.status
      deadline = setTimeout(devicesChanged, next.status.expiresAt - Date.now())
    } catch (error) {
      if (!(error instanceof Error)) {
        throw error
      }
      if (operation === controller) {
        fail(available ? 'unavailable' : 'storage')
      }
    } finally {
      if (operation === controller) {
        operation = undefined
      }
    }
  }

  async function confirm(code: string): Promise<void> {
    if (operation || !pending) {
      return
    }
    devicesChanged()
    if (!pending) {
      return
    }
    if (!/^\d{8}$/.test(code)) {
      status = { ...pending.status, error: 'invalid_code' }
      return
    }
    const controller = new AbortController()
    operation = controller
    const current = pending
    let saved: SavedRemoteHost
    try {
      const binding = await confirmHostOffer(current.offer, code, controller.signal)
      if (operation !== controller) {
        return
      }
      saved = { deviceId: current.deviceId, binding }
    } catch (error) {
      if (!(error instanceof Error)) {
        throw error
      }
      if (operation === controller) {
        cancel()
        fail(current.status.expiresAt <= Date.now() ? 'expired' : 'invalid_code')
      }
      return
    }
    pending = undefined
    clearTimeout(deadline)
    try {
      if (
        !rpc.getDeviceRegistry()?.activateRemoteMobileTicket(saved.deviceId, current.deviceToken)
      ) {
        return fail('expired')
      }
      deviceId = saved.deviceId
      status = { state: 'connecting', server: saved.binding.server }
      await storage.save(saved)
    } catch (error) {
      if (!(error instanceof Error)) {
        throw error
      }
      if (operation === controller) {
        deviceId = undefined
        rpc.discardPendingMobilePairingDevice(saved.deviceId)
        fail('storage')
      }
      return
    } finally {
      if (operation === controller) {
        operation = undefined
      }
    }
    if (!controller.signal.aborted) {
      connect(saved)
    }
  }

  async function command(input: unknown): Promise<RemoteStatus> {
    await ready
    if (stopped) {
      throw new Error('Remote host stopped')
    }
    const request: RemoteCommand = commands.parse(input)
    if (request.type === 'status' && pending && pending.status.expiresAt <= Date.now()) {
      devicesChanged()
    }
    switch (request.type) {
      case 'start':
        await start(request.server)
        break
      case 'confirm':
        await confirm(request.code)
        break
      case 'cancel':
        if (!deviceId) {
          release()
        }
        break
      case 'disconnect':
        await forget()
        break
      case 'status':
        break
    }
    return deviceId && rpc.getMobileSocketWiring()?.hasDirectMobileConnection(deviceId)
      ? { state: 'connected', server: status.server, path: 'lan' }
      : status
  }

  async function restore(): Promise<void> {
    let saved: SavedRemoteHost | null
    try {
      saved = await storage.load()
    } catch (error) {
      if (!(error instanceof Error)) {
        throw error
      }
      return fail('storage')
    }
    if (saved && !stopped) {
      connect(saved)
    }
  }
  const ready = restore()
  return {
    command,
    devicesChanged,
    stop() {
      stopped = true
      release()
    }
  }
}
