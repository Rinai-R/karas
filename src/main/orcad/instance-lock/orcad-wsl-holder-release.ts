/**
 * Lets a WSL distro stop once its karasd idle-stops with nothing left to keep (R40). The desktop's
 * holder keeps the distro up; it reads this request and ends after karasd's pid exits.
 */
import { rmSync } from 'node:fs'
import { join } from 'node:path'
import { KARASD_WSL_HOLDER_RELEASE_FILENAME } from '../../../shared/remote-runtime/orcad-lifecycle/orcad-idle-exit'
import { writeSecureFile } from '../../../shared/secure-storage/secure-file'
import { KARASD_WSL_HOST_ENV } from '../../../shared/remote-runtime/serve-supervisor/orcad-server-launch-env'
import type { OrcadDaemonRetirement } from '../daemon/orcad-daemon-retirement'

export function orcadWslHolderReleasePath(userDataPath: string): string {
  return join(userDataPath, KARASD_WSL_HOLDER_RELEASE_FILENAME)
}

/**
 * Only a WSL-host launch has a holder, and only a daemon that proved itself empty and left shows
 * no terminal would die with the distro. Why the launch marker: a setsid'd karasd may lack WSL_DISTRO_NAME.
 */
export function idleStopMayReleaseWslHolder(
  env: NodeJS.ProcessEnv,
  daemon: OrcadDaemonRetirement
): boolean {
  return env[KARASD_WSL_HOST_ENV] === '1' && daemon.retirement === 'retired'
}

export function requestOrcadWslHolderRelease(userDataPath: string, pid = process.pid): void {
  writeSecureFile(orcadWslHolderReleasePath(userDataPath), `${pid}\n`)
}

/**
 * A starting karasd may be given work, so any earlier request no longer stands. WSL-host launches
 * only; never throws, so a locked or unwritable data root cannot fail a start or a stop.
 */
export function withdrawOrcadWslHolderRelease(
  userDataPath: string,
  env: NodeJS.ProcessEnv = process.env
): void {
  if (env[KARASD_WSL_HOST_ENV] !== '1') {
    return
  }
  try {
    rmSync(orcadWslHolderReleasePath(userDataPath), { force: true })
  } catch (error) {
    console.error('[karasd] could not withdraw the WSL holder release request:', error)
  }
}
