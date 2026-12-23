import type { RestoreSpawnIntent } from '../../../../../shared/terminal/pty/admission/spawn-admission-contract'
import { TERMINAL_SPAWN_INTENT_RUNTIME_CAPABILITY } from '../../../../../shared/terminal/runtime-policy/terminal-runtime-capabilities'
import { runtimeEnvironmentSupportsCapabilities } from '../../rpc/compatibility/runtime-capability-proof'

const OPTIONAL_SPAWN_INTENT = [TERMINAL_SPAWN_INTENT_RUNTIME_CAPABILITY] as const
export async function remoteRestoreCapabilityParams(
  environmentId: string,
  intent: RestoreSpawnIntent | undefined
): Promise<{
  spawnIntentParams: { spawnIntent?: RestoreSpawnIntent }
}> {
  if (!intent) {
    return { spawnIntentParams: {} }
  }
  try {
    const results = await runtimeEnvironmentSupportsCapabilities(
      environmentId,
      OPTIONAL_SPAWN_INTENT,
      undefined,
      OPTIONAL_SPAWN_INTENT
    )
    return {
      spawnIntentParams: results[0] ? { spawnIntent: intent } : {}
    }
  } catch {
    // Why: a failed read-only probe proves nothing; an undeclared restore is only ever paced.
    return { spawnIntentParams: {} }
  }
}
