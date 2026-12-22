import { hasReachedAppVersion } from '../../../../shared/app-lifecycle/identity/app-version'
import type { AgentCliVersionCheck } from '../../../agent-launch/preflight/agent-cli-version-probe'
import {
  PI_BOT_TOOLS_EXTENSION_FILE,
  PI_BOT_TOOLS_EXTENSION_SOURCE,
  piBotToolsConfig
} from '../../../bots/bot-tools-pi'
import { privatePiGrant } from '../../../bots/knowledge/private-launch'
import { PI_PRIVATE_TOOLS } from '../../../bots/knowledge/pi-private-tools'
import type { SessionMcpTools } from '../../../mcp-servers/session-mcp-tools'
import { piTitlebarExtensionService } from '../../managed-extensions/titlebar-extension-service'
import { ensurePiBackgroundWorkBridge } from '../background-work/rpc-background-work-bridge'
import { writePiExtensionFile } from './pi-extension-file'
import { PI_LIMITED_TOOLS_MINIMUM_VERSION, type PiRpcLaunchOptions } from './rpc-launch'
import type { PiRpcLaunchPartDeps } from './rpc-launch-resolution'

export async function piLaunchExtensions(
  deps: PiRpcLaunchPartDeps,
  tools: SessionMcpTools,
  agentDir: string,
  cwd: string,
  prefixArgs: readonly string[],
  version: AgentCliVersionCheck
): Promise<Pick<PiRpcLaunchOptions, 'privateTools' | 'backgroundWork' | 'botTools'>> {
  const grant = await privatePiGrant(
    tools,
    agentDir,
    cwd,
    !prefixArgs.length &&
      version.status === 'ready' &&
      hasReachedAppVersion(version.version, PI_LIMITED_TOOLS_MINIMUM_VERSION)
  )
  if (grant) {
    const extension = await writePiExtensionFile(
      deps.dataDirectory,
      'karas-private.ts',
      PI_PRIVATE_TOOLS
    )
    return { privateTools: { ...grant, extension } }
  }

  if (deps.managedExtensionsEnabled?.()) {
    piTitlebarExtensionService.installManagedExtensions(agentDir, 'pi')
  }
  const backgroundWork = await (
    deps.ensureBackgroundWorkBridge ??
    (() =>
      ensurePiBackgroundWorkBridge((error) =>
        deps.logger?.warn('Pi chat starts without its background-work bridge', {
          scope: 'pi-background-work',
          error
        })
      ))
  )()
  const servers = piBotToolsConfig(tools)
  const result: Pick<PiRpcLaunchOptions, 'backgroundWork' | 'botTools'> = backgroundWork
    ? { backgroundWork }
    : {}
  if (servers) {
    const extension = await writePiExtensionFile(
      deps.dataDirectory,
      PI_BOT_TOOLS_EXTENSION_FILE,
      PI_BOT_TOOLS_EXTENSION_SOURCE
    )
    result.botTools = { extension, servers }
  }
  return result
}
