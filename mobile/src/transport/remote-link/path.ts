import type { RemotePath } from '../../../../src/shared/remote-runtime/remote-link/contract'

export type RemoteConnectionPath = 'remote' | 'p2p' | 'turn' | 'remote-relay'

export function remoteConnectionPath(path: RemotePath): RemoteConnectionPath {
  return path === 'relay' ? 'remote-relay' : path
}

export function isRemoteConnectionPath(path?: string | null): path is RemoteConnectionPath {
  return path === 'remote' || path === 'p2p' || path === 'turn' || path === 'remote-relay'
}
