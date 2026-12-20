import { KARASD_IDLE_TIMEOUT_ENV } from '../orcad-lifecycle/orcad-idle-exit-env'
import { KARASD_MANAGED_ACTIVATION_ROOT_ENV } from './orcad-managed-launch-env'

/** WSL-host launch marker; SSH guests and WSLg retain their original PATH. */
export const KARASD_WSL_HOST_ENV = 'KARAS_WSL_KARASD_HOST'

/** Desktop-provided registry ID; guests cannot read it themselves. */
export const KARASD_WSL_DISTRO_GUID_ENV = 'KARAS_WSL_DISTRO_GUID'

/** The AppImage file `karas serve` runs from: karasd's slot has no Electron, so its browser helper launches this. */
export const KARAS_SERVE_APPIMAGE_ENV = 'KARAS_SERVE_APPIMAGE'

/**
 * What a client puts in a server's launch env. A user's own `karasd` started from one of the
 * server's shells is not that server, so every pane scrubs these.
 */
export const KARASD_SERVER_LAUNCH_ENV_KEYS = [
  // Not client-managed.
  KARASD_MANAGED_ACTIVATION_ROOT_ENV,
  // Keeps the default idle window.
  KARASD_IDLE_TIMEOUT_ENV,
  // Not a WSL host: no migration capabilities, no /mnt/c refusal, no account-push wait.
  KARASD_WSL_HOST_ENV,
  KARASD_WSL_DISTRO_GUID_ENV,
  // A user's own karasd must look up its own installed app.
  KARAS_SERVE_APPIMAGE_ENV
] as const
