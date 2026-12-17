import { z } from 'zod'
import { lazyZodSchema } from '../../../shared/schema/lazy-zod-schema'
import { sliceAtCodeUnitLimit } from '../../../shared/text/surrogate-safe-text-slice'
import type {
  NativeChatCommandStep,
  NativeChatCommandStepState
} from '../../../shared/native-chat/tools/native-chat-tool-identity'

const MAX_COMMAND_STEPS = 64
const MAX_STEP_COMMAND_CHARS = 400
const MAX_ANCESTOR_HOPS = 64

const traceNodeSchema = lazyZodSchema(() =>
  z.looseObject({
    k: z.string(),
    lo: z.number().int().nonnegative(),
    hi: z.number().int().nonnegative(),
    p: z.number().int().nonnegative().optional(),
    state: z.string().optional(),
    st: z.number().int().optional(),
    ns: z.number().nonnegative().optional(),
    at: z.number().nonnegative().optional(),
    end_ns: z.number().nonnegative().optional(),
    live: z.union([z.number().finite(), z.boolean()]).optional()
  })
)

const traceUnitSchema = lazyZodSchema(() =>
  z.looseObject({
    at: z.number().int().nonnegative().optional(),
    callout: z.unknown().optional(),
    runner: z.unknown().optional(),
    source: z.union([z.string(), z.array(z.number().int().min(0).max(255))]).optional(),
    nodes: z.array(traceNodeSchema)
  })
)

const ompShellTraceSchema = lazyZodSchema(() =>
  z.looseObject({
    script: z.string(),
    status: z.number().int().optional(),
    t_ns: z.number().nonnegative().optional(),
    units: z.array(traceUnitSchema)
  })
)

type TraceNode = {
  k: string
  lo: number
  hi: number
  p?: number
  state?: string
  st?: number
  ns?: number
  at?: number
  end_ns?: number
  live?: number | boolean
}

function mapTraceState(
  rawState: string | undefined,
  live: number | boolean | undefined
): NativeChatCommandStepState {
  if (live === true || (typeof live === 'number' && live !== 0) || rawState === 'running') {
    return 'running'
  }
  switch (rawState) {
    case 'ok':
      return 'completed'
    case 'fail':
      return 'failed'
    case 'skipped':
      return 'skipped'
    case undefined:
    default:
      return 'pending'
  }
}

function isTopLevelPipeline(nodes: readonly TraceNode[], node: TraceNode): boolean {
  if (node.k !== 'pipeline') {
    return false
  }
  let cursor = node.p
  let hops = 0
  while (cursor !== undefined) {
    if (hops >= MAX_ANCESTOR_HOPS) {
      return false
    }
    const ancestor = nodes[cursor]
    if (!ancestor) {
      return true
    }
    if (ancestor.k !== 'and_or') {
      return false
    }
    cursor = ancestor.p
    hops += 1
  }
  return true
}

function isDescendantOf(
  nodes: readonly TraceNode[],
  index: number,
  ancestorIndex: number
): boolean {
  let cursor = nodes[index]?.p
  let hops = 0
  while (cursor !== undefined && hops < MAX_ANCESTOR_HOPS) {
    if (cursor === ancestorIndex) {
      return true
    }
    cursor = nodes[cursor]?.p
    hops += 1
  }
  return false
}

function summarizePipelineChildren(
  nodes: readonly TraceNode[],
  pipelineIndex: number,
  pipelineState: NativeChatCommandStepState,
  traceTimeNs: number | undefined
): { state: NativeChatCommandStepState; durationMs?: number; exitCode?: number } {
  const pipelineNode = nodes[pipelineIndex]
  const simpleChildren: TraceNode[] = []
  for (let i = 0; i < nodes.length; i += 1) {
    const candidate = nodes[i]
    if (candidate?.k === 'simple' && isDescendantOf(nodes, i, pipelineIndex)) {
      simpleChildren.push(candidate)
    }
  }
  if (simpleChildren.length === 0) {
    const durationMs =
      pipelineNode?.ns !== undefined
        ? Math.round(pipelineNode.ns / 1e6)
        : pipelineState === 'running' && traceTimeNs !== undefined && pipelineNode?.at !== undefined
          ? Math.max(0, Math.round((traceTimeNs - pipelineNode.at) / 1e6))
          : pipelineNode?.at !== undefined &&
              pipelineNode.end_ns !== undefined &&
              pipelineNode.end_ns >= pipelineNode.at
            ? Math.round((pipelineNode.end_ns - pipelineNode.at) / 1e6)
            : undefined
    const exitCode =
      pipelineState === 'failed' || pipelineState === 'completed' ? pipelineNode?.st : undefined
    return {
      state: pipelineState,
      ...(durationMs !== undefined ? { durationMs } : {}),
      ...(exitCode !== undefined ? { exitCode } : {})
    }
  }

  let hasLiveChild = false
  let minStartNs = Number.POSITIVE_INFINITY
  let maxEndNs = -1
  let maxChildNs = -1
  for (const child of simpleChildren) {
    if (
      child.live === true ||
      (typeof child.live === 'number' && child.live !== 0) ||
      child.state === 'running'
    ) {
      hasLiveChild = true
    }
    if (child.at !== undefined && child.at < minStartNs) {
      minStartNs = child.at
    }
    if (child.end_ns !== undefined && child.end_ns > maxEndNs) {
      maxEndNs = child.end_ns
    }
    if (child.ns !== undefined && child.ns > maxChildNs) {
      maxChildNs = child.ns
    }
  }

  const effectiveState: NativeChatCommandStepState = hasLiveChild ? 'running' : pipelineState
  let durationMs: number | undefined
  if (effectiveState === 'running' && traceTimeNs !== undefined && Number.isFinite(minStartNs)) {
    durationMs = Math.max(0, Math.round((traceTimeNs - minStartNs) / 1e6))
  } else if (pipelineNode?.ns !== undefined) {
    durationMs = Math.round(pipelineNode.ns / 1e6)
  } else if (Number.isFinite(minStartNs) && maxEndNs >= minStartNs) {
    durationMs = Math.round((maxEndNs - minStartNs) / 1e6)
  } else if (maxChildNs >= 0) {
    durationMs = Math.round(maxChildNs / 1e6)
  }

  const lastExecutedChild = simpleChildren.findLast(
    (child) => child.state !== 'skipped' && child.state !== 'pending' && child.st !== undefined
  )
  const failingChild = simpleChildren.findLast(
    (child) => child.state === 'fail' && child.st !== undefined
  )
  const exitCode =
    effectiveState === 'failed'
      ? (pipelineNode?.st ?? failingChild?.st ?? lastExecutedChild?.st)
      : effectiveState === 'completed'
        ? (pipelineNode?.st ?? lastExecutedChild?.st)
        : undefined

  return {
    state: effectiveState,
    ...(durationMs !== undefined ? { durationMs } : {}),
    ...(exitCode !== undefined ? { exitCode } : {})
  }
}

function sliceCommandText(sourceBytes: Buffer, lo: number, hi: number): string {
  if (hi <= lo || lo >= sourceBytes.length) {
    return ''
  }
  const text = sourceBytes.subarray(lo, Math.min(hi, sourceBytes.length)).toString('utf8').trim()
  if (text.length <= MAX_STEP_COMMAND_CHARS) {
    return text
  }
  return `${sliceAtCodeUnitLimit(text, MAX_STEP_COMMAND_CHARS - 1)}…`
}

/**
 * Extracts engine-agnostic per-statement execution steps from OMP's `details.trace` payload.
 * Returns undefined when the trace is absent, invalid, or yields no executable statements.
 */
export function extractOmpShellCommandSteps(
  rawTrace: unknown
): NativeChatCommandStep[] | undefined {
  const parsed = ompShellTraceSchema.safeParse(rawTrace)
  if (!parsed.success) {
    return undefined
  }
  const trace = parsed.data
  const scriptBytes = Buffer.from(trace.script, 'utf8')
  const steps: NativeChatCommandStep[] = []

  for (const unit of trace.units) {
    if (unit.callout || unit.runner) {
      continue
    }
    const unitBytes =
      unit.at !== undefined
        ? scriptBytes.subarray(unit.at)
        : unit.source !== undefined
          ? typeof unit.source === 'string'
            ? Buffer.from(unit.source, 'utf8')
            : Buffer.from(unit.source)
          : null
    if (!unitBytes) {
      continue
    }

    let unitAdded = 0
    for (let i = 0; i < unit.nodes.length; i += 1) {
      if (steps.length >= MAX_COMMAND_STEPS) {
        break
      }
      const node = unit.nodes[i]
      if (!node || !isTopLevelPipeline(unit.nodes, node)) {
        continue
      }
      const command = sliceCommandText(unitBytes, node.lo, node.hi)
      if (!command) {
        continue
      }
      const summary = summarizePipelineChildren(
        unit.nodes,
        i,
        mapTraceState(node.state, node.live),
        trace.t_ns
      )
      steps.push({
        command,
        state: summary.state,
        ...(summary.durationMs !== undefined ? { durationMs: summary.durationMs } : {}),
        ...(summary.exitCode !== undefined ? { exitCode: summary.exitCode } : {})
      })
      unitAdded += 1
    }

    if (unitAdded === 0) {
      for (const node of unit.nodes) {
        if (steps.length >= MAX_COMMAND_STEPS) {
          break
        }
        if (node.k !== 'simple') {
          continue
        }
        const command = sliceCommandText(unitBytes, node.lo, node.hi)
        if (!command) {
          continue
        }
        const state = mapTraceState(node.state, node.live)
        const durationMs =
          node.ns !== undefined
            ? Math.round(node.ns / 1e6)
            : state === 'running' && trace.t_ns !== undefined && node.at !== undefined
              ? Math.max(0, Math.round((trace.t_ns - node.at) / 1e6))
              : undefined
        steps.push({
          command,
          state,
          ...(durationMs !== undefined ? { durationMs } : {}),
          ...(node.st !== undefined ? { exitCode: node.st } : {})
        })
      }
    }
  }

  return steps.length > 0 ? steps : undefined
}
