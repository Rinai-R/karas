import { stat } from 'node:fs/promises'
import { join } from 'node:path'
import type { RemoteStatus } from '../../shared/remote-runtime/remote-link/desktop'
import type { OrcaRuntimeRpcServer } from '../runtime/rpc/server/runtime-rpc'
import type { RemoteHost } from './host'

type Desktop = {
  path: string
  host?: RemoteHost
  loading?: Promise<RemoteHost>
}

// Only desktop startup opts in. Headless servers can share the same user data directory.
const desktops = new WeakMap<OrcaRuntimeRpcServer, Desktop>()

function load(rpc: OrcaRuntimeRpcServer, desktop: Desktop): Promise<RemoteHost> {
  desktop.loading ??= Promise.all([import('./host'), import('./storage')]).then(
    ([host, storage]) => {
      if (desktops.get(rpc) !== desktop) {
        throw new Error('Desktop stopped')
      }
      desktop.host = host.createRemoteHost(rpc, storage.remoteHostStorage(desktop.path))
      return desktop.host
    }
  )
  return desktop.loading
}

export function startRemoteDesktop(rpc: OrcaRuntimeRpcServer, directory: string): void {
  const desktop = { path: join(directory, 'mobile-remote-link.enc') }
  desktops.set(rpc, desktop)
  void stat(desktop.path)
    .then(async () => {
      if (desktops.get(rpc) === desktop) {
        await load(rpc, desktop)
      }
    })
    .catch((error: unknown) => {
      if (error instanceof Error && 'code' in error && error.code === 'ENOENT') {
        return
      }
      if (desktops.get(rpc) === desktop) {
        console.warn(
          '[mobile] Remote startup unavailable',
          error instanceof Error ? error.name : 'unknown'
        )
      }
    })
}

export function remoteDevicesChanged(rpc: OrcaRuntimeRpcServer): void {
  const host = desktops.get(rpc)?.host
  // A registry notification can precede adoption of the new list.
  if (host) {
    queueMicrotask(host.devicesChanged)
  }
}

export async function remoteDesktopCommand(
  rpc: OrcaRuntimeRpcServer,
  input: unknown
): Promise<RemoteStatus> {
  const desktop = desktops.get(rpc)
  if (!desktop) {
    throw new Error('Desktop runtime unavailable')
  }
  return (await load(rpc, desktop)).command(input)
}

export function stopRemoteDesktop(rpc: OrcaRuntimeRpcServer): void {
  const desktop = desktops.get(rpc)
  desktops.delete(rpc)
  desktop?.host?.stop()
}
