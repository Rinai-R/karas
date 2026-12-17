import { z } from 'zod'
import type { NativeChatCommandStep } from '../../../shared/native-chat/tools/native-chat-tool-identity'
import { lazyZodSchema } from '../../../shared/schema/lazy-zod-schema'
import type { ToolCallUpdate } from '../generated/acp-protocol.generated'

const rawStreamsSchema = lazyZodSchema(() =>
  z.object({ stdout: z.string().optional(), stderr: z.string().optional() })
)
const rawRecordSchema = lazyZodSchema(() => z.looseObject({}))
const rawExitCodeSchema = lazyZodSchema(() => z.number().int().safe())
const rawDurationMsSchema = lazyZodSchema(() => z.number().finite().nonnegative())
const rawCommandStepsSchema = lazyZodSchema(() =>
  z.array(
    z.object({
      command: z.string(),
      state: z.enum(['pending', 'running', 'completed', 'failed', 'skipped']),
      durationMs: z.number().finite().nonnegative().optional(),
      exitCode: z.number().int().optional()
    })
  )
)

export type AcpToolRawExecutionMeta = {
  exitCode?: number
  durationMs?: number
  commandSteps?: NativeChatCommandStep[]
}

export function extractAcpToolExecutionMeta(
  rawOutput: unknown
): AcpToolRawExecutionMeta | undefined {
  const parsed = rawRecordSchema.safeParse(rawOutput)
  if (!parsed.success) {
    return undefined
  }
  const record = parsed.data
  const exitCode = rawExitCodeSchema.safeParse(record.exitCode)
  const durationMs = rawDurationMsSchema.safeParse(record.durationMs)
  const commandSteps = rawCommandStepsSchema.safeParse(record.commandSteps)
  if (!exitCode.success && !durationMs.success && !commandSteps.success) {
    return undefined
  }
  return {
    ...(exitCode.success ? { exitCode: exitCode.data } : {}),
    ...(durationMs.success ? { durationMs: durationMs.data } : {}),
    ...(commandSteps.success ? { commandSteps: commandSteps.data } : {})
  }
}

export function extractAcpToolOutputText(update: ToolCallUpdate): string | undefined {
  const text = update.content?.flatMap((block) =>
    block.type === 'content' && block.content.type === 'text' ? [block.content.text] : []
  )
  if (text?.length) {
    return text.join('\n')
  }
  if (update.rawOutput === undefined) {
    return undefined
  }
  if (typeof update.rawOutput === 'string') {
    return update.rawOutput
  }
  const streams = rawStreamsSchema.safeParse(update.rawOutput)
  if (streams.success && (streams.data.stdout !== undefined || streams.data.stderr !== undefined)) {
    return [streams.data.stdout, streams.data.stderr]
      .filter((value) => value !== undefined)
      .join('\n')
  }
  return JSON.stringify(update.rawOutput) ?? ''
}
