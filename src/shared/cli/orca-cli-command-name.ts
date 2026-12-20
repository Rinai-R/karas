import { getAppEnvironment, hasAppEnvironment } from '../app-lifecycle/app-environment'

export function getOrcaCliCommandNameForPlatform(platform: NodeJS.Platform): string {
  if (platform === 'linux') {
    return 'karas-ide'
  }
  if (platform === 'win32') {
    return 'karas.cmd'
  }
  return 'karas'
}

/** The GNOME-conflict `karas-ide` rename is desktop-only: SSH relays and headless Karas servers put plain `karas` on PATH. */
export function skipsLinuxOrcaCliRename(isRemote: boolean | undefined): boolean {
  if (isRemote) {
    return true
  }
  // Only a headless server publishes its own launcher; Windows ones (WSL launches) keep the rename.
  const launcher = hasAppEnvironment() ? getAppEnvironment().getCliLauncherPath?.() : null
  return launcher?.endsWith('/karas') ?? false
}
