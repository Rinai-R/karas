import { z } from 'zod'
import { lazyZodSchema } from '../../../schema/lazy-zod-schema'
import type {
  AgentLaunchConfig,
  TerminalLaunchResult
} from '../../../agent-session/lifecycle/agent-session-resume'
import { isTuiAgent } from '../../../agent-launch/catalog/tui-agent-config'
import type { TuiAgent } from '../../../agent-launch/catalog/tui-agent'
import { ResumeProviderSessionParam } from '../../../rpc-contract/terminal/terminal-unary-params'
import { agentLaunchConfigBaseSchema } from '../../../agent-launch/startup/agent-launch-config'

/** A launch recipe for a pane the window was not shown; the reveal otherwise carries it. */
export type PaneLaunchRecipe = Pick<TerminalLaunchResult, 'launchToken' | 'launchAgent'> & {
  tabId: string
  leafId: string
  launchConfig: AgentLaunchConfig
}

export type TerminalAttachmentLaunchResult = TerminalLaunchResult & {
  ptyId: string
  incarnationId: string
}

const launchResultSchema = lazyZodSchema(() =>
  z.object({
    ptyId: z.string().min(1),
    incarnationId: z.string().min(1),
    launchConfig: agentLaunchConfigBaseSchema.optional(),
    launchAgent: z.custom<TuiAgent>(isTuiAgent).optional(),
    launchToken: z.string().min(1).optional(),
    resumeProviderSession: ResumeProviderSessionParam.optional()
  })
)

export function parseTerminalAttachmentLaunchResult(
  value: unknown
): TerminalAttachmentLaunchResult | undefined {
  const result = launchResultSchema.safeParse(value)
  return result.success ? result.data : undefined
}
