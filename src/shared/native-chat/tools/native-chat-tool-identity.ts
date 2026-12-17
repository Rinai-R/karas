import type { NativeChatMcpAppRef } from '../mcp-apps/native-chat-mcp-app'
import { formatNativeChatDuration } from '../transcript/turns/native-chat-turn-status'
import { sliceAtCodeUnitLimit } from '../../text/surrogate-safe-text-slice'

export type NativeChatWebSearchResult = { title: string; url: string }

export type NativeChatCommandStepState = 'pending' | 'running' | 'completed' | 'failed' | 'skipped'

/** Engine-agnostic per-statement execution snapshot for shell/command tool calls. */
export type NativeChatCommandStep = {
  command: string
  state: NativeChatCommandStepState
  durationMs?: number
  exitCode?: number
}

export function normalizeCommandStepState(state: string): NativeChatCommandStepState {
  switch (state) {
    case 'pending':
    case 'running':
    case 'completed':
    case 'failed':
    case 'skipped':
      return state
    default:
      return 'pending'
  }
}

/** Normalizes open-vocabulary step states and closes any stale 'running' steps once the call settles. */
export function normalizeCommandStepsForToolState(
  steps:
    | readonly { command: string; state: string; durationMs?: number; exitCode?: number }[]
    | undefined,
  toolState: string
): NativeChatCommandStep[] | undefined {
  if (!steps) {
    return undefined
  }
  const settled = toolState !== 'running'
  const fallbackRunningState: NativeChatCommandStepState =
    toolState === 'failed' ? 'failed' : 'completed'
  return steps.map((step) => {
    const normalized = normalizeCommandStepState(step.state)
    const state = settled && normalized === 'running' ? fallbackRunningState : normalized
    return {
      command: step.command,
      state,
      ...(step.durationMs !== undefined ? { durationMs: step.durationMs } : {}),
      ...(step.exitCode !== undefined ? { exitCode: step.exitCode } : {})
    }
  })
}

/** Merges fallback fields from a previously saved tool-call row into an update, settling running steps. */
export function mergeSavedToolCallFields<
  T extends NativeChatToolMetadata & {
    name: string
    input: unknown
    state: string
    output?: unknown
    mcpApp?: unknown
  }
>(body: T, saved: T): T {
  const output = body.output ?? saved.output
  const images = body.outputImagePaths ?? saved.outputImagePaths
  const commandSteps = normalizeCommandStepsForToolState(
    body.commandSteps ?? saved.commandSteps,
    body.state
  )
  const mcpApp = body.mcpApp ?? saved.mcpApp
  return {
    ...body,
    name: saved.name,
    input: body.input ?? saved.input,
    ...(output ? { output } : {}),
    ...(commandSteps ? { commandSteps } : {}),
    ...(images ? { outputImagePaths: images } : {}),
    ...(mcpApp ? { mcpApp } : {})
  }
}

export type NativeChatMcpIdentity = { server: string; tool: string }

export type NativeChatToolMetadata = {
  mcpIdentity?: NativeChatMcpIdentity
  exitCode?: number
  durationMs?: number
  webSearchResults?: NativeChatWebSearchResult[]
  /** Per-statement progress/timing/exit status when the agent runtime reports structured shell execution. */
  commandSteps?: NativeChatCommandStep[]
  /** Host attachment-store paths of images the tool returned; the bytes never ride the journal. */
  outputImagePaths?: string[]
}

/** A block names its app's journal row; the host keeps where the app is stored. */
export type NativeChatToolCallBlockMetadata = NativeChatToolMetadata & {
  mcpApp?: NativeChatMcpAppRef
}

export function toolExecutionMetadata(item: Record<string, unknown>): NativeChatToolMetadata {
  const durationMs = item.durationMs ?? item.duration_ms
  return {
    ...(typeof item.exitCode === 'number' && Number.isSafeInteger(item.exitCode)
      ? { exitCode: item.exitCode }
      : {}),
    ...(typeof durationMs === 'number' && Number.isFinite(durationMs) && durationMs >= 0
      ? { durationMs }
      : {})
  }
}

export function formatToolDuration(
  durationMs: unknown,
  formatMilliseconds: (value: number) => string = (value) => `${value}ms`
): string | null {
  if (typeof durationMs !== 'number' || !Number.isFinite(durationMs) || durationMs < 0) {
    return null
  }
  return durationMs < 1000
    ? formatMilliseconds(Math.round(durationMs))
    : formatNativeChatDuration(durationMs / 1000)
}

/** Only explicit provider identity or the reserved MCP prefix proves a tool is MCP. */
export function mcpToolIdentity(
  name: string,
  identity?: NativeChatMcpIdentity
): NativeChatMcpIdentity | null {
  const match = /^mcp__([^\s]+?)__(\S+)$/.exec(name.trim())
  const server = identity?.server ?? match?.[1]
  const tool = identity?.tool ?? match?.[2]
  if (!server || !tool) {
    return null
  }
  const label = server.replace(/[_-]+/g, ' ')
  return {
    server: label.charAt(0).toUpperCase() + label.slice(1),
    tool: tool.replace(/[_-]+/g, ' ')
  }
}

export const MAX_TOOL_SEARCH_RESULTS = 5
const MAX_SEARCH_RESULT_SCAN = 100
const MAX_SEARCH_URL_LENGTH = 2048
const MAX_SEARCH_TITLE_LENGTH = 200

/** A bounded, link-safe subset; the provider's full output remains the detail fallback. */
export function toolWebSearchResults(value: unknown): NativeChatWebSearchResult[] {
  if (!Array.isArray(value)) {
    return []
  }
  const results: NativeChatWebSearchResult[] = []
  const seen = new Set<string>()
  for (const entry of value.slice(0, MAX_SEARCH_RESULT_SCAN)) {
    if (!entry || typeof entry !== 'object' || typeof entry.url !== 'string') {
      continue
    }
    const url = entry.url.trim()
    if (url.length > MAX_SEARCH_URL_LENGTH || !/^https?:\/\//i.test(url)) {
      continue
    }
    try {
      const parsed = new URL(url)
      if (!parsed.hostname || parsed.username || parsed.password || seen.has(parsed.href)) {
        continue
      }
      seen.add(parsed.href)
    } catch {
      continue
    }
    const title = typeof entry.title === 'string' ? entry.title.trim() : ''
    results.push({ title: sliceAtCodeUnitLimit(title, MAX_SEARCH_TITLE_LENGTH) || url, url })
    if (results.length === MAX_TOOL_SEARCH_RESULTS) {
      break
    }
  }
  return results
}
