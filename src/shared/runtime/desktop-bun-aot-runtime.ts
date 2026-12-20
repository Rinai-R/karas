import { isAbsolute } from 'node:path'
import { getAppEnvironment, hasAppEnvironment } from '../app-lifecycle/app-environment'

export const KARAS_DESKTOP_BUN_AOT_RUNTIME_ENV = 'KARAS_DESKTOP_BUN_AOT_RUNTIME'
export const KARAS_DISABLE_BUN_AOT_RUNTIME_ENV = 'KARAS_DISABLE_BUN_AOT_RUNTIME'

const INSTALLED_PATH_SLOT = Symbol.for('karas.runtime.installedBunAotPath')

type InstalledSlot = { [INSTALLED_PATH_SLOT]?: string | null }

function installedSlot(): InstalledSlot {
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: Symbol-keyed process-global slot matching app-environment.ts.
  return globalThis as unknown as InstalledSlot
}

/** Records the verified on-demand AOT runtime path resolved at startup (zero sync fs on hot paths). */
export function setInstalledBunAotRuntimePath(binaryPath: string | null): void {
  installedSlot()[INSTALLED_PATH_SLOT] = binaryPath && isAbsolute(binaryPath) ? binaryPath : null
}

export function getInstalledBunAotRuntimePath(): string | null {
  return installedSlot()[INSTALLED_PATH_SLOT] ?? null
}

/**
 * Resolves the compiled multi-dispatch `karas-runtime` Bun AOT binary for Desktop helper processes
 * (`daemon-entry`, `daemon-relay-entry`, `session-scanner-service-entry`, `computer-sidecar`,
 * `backend-entry`). Respects `KARAS_DISABLE_BUN_AOT_RUNTIME=1` as an instant kill-switch.
 */
export function resolveDesktopBunAotRuntimePath(
  env: NodeJS.ProcessEnv = process.env
): string | null {
  if (env[KARAS_DISABLE_BUN_AOT_RUNTIME_ENV] === '1') {
    return null
  }
  const installed = getInstalledBunAotRuntimePath()
  if (installed) {
    return installed
  }
  if (hasAppEnvironment() && getAppEnvironment().isPackaged()) {
    return null
  }
  const configured = env[KARAS_DESKTOP_BUN_AOT_RUNTIME_ENV]?.trim()
  if (!configured || !isAbsolute(configured)) {
    return null
  }
  return configured
}
