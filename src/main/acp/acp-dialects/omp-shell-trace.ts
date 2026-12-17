import { z } from 'zod'
import { lazyZodSchema } from '../../../shared/schema/lazy-zod-schema'
import type {
  NativeChatCommandStep,
  NativeChatCommandStepState
} from '../../../shared/native-chat/tools/native-chat-tool-identity'

const MAX_COMMAND_STEPS = 64
const MAX_STEP_COMMAND_CHARS = 400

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
    live: z.boolean().optional()
  })
)

const traceUnitSchema = lazyZodSchema(() =>
  z.looseObject({
    at: z.number().int().nonnegative().optional(),
    callout: z.unknown().optional(),
    runner: z.unknown().optional(),
    source: z.string().optional(),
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
  live?: boolean
}

function mapTraceState(
  rawState: string | undefined,
  live: boolean | undefined
): NativeChatCommandStepState {
  if (live === true || rawState === 'running') {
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
  if (node.p === undefined) {
    return true
  }
  const parent = nodes[node.p]
  return parent === undefined || parent.k === 'and_or' || parent.k === 'list'
}

function isDescendantOf(
  nodes: readonly TraceNode[],
  index: number,
  ancestorIndex: number
): boolean {
  let cursor = nodes[index]?.p
  let hops = 0
  while (cursor !== undefined && hops < 32) {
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
  const simpleChildren: TraceNode[] = []
  for (let i = 0; i < nodes.length; i += 1) {
    const candidate = nodes[i]
    if (candidate?.k === 'simple' && isDescendantOf(nodes, i, pipelineIndex)) {
      simpleChildren.push(candidate)
    }
  }
  if (simpleChildren.length === 0) {
    return { state: pipelineState }
  }

  let hasLiveChild = false
  let minStartNs = Number.POSITIVE_INFINITY
  let maxEndNs = -1
  let maxChildNs = -1
  for (const child of simpleChildren) {
    if (child.live === true || child.state === 'running') {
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
  } else if (Number.isFinite(minStartNs) && maxEndNs >= minStartNs) {
    durationMs = Math.round((maxEndNs - minStartNs) / 1e6)
  } else if (maxChildNs >= 0) {
    durationMs = Math.round(maxChildNs / 1e6)
  }

  const lastChild = simpleChildren.at(-1)
  const failingChild = simpleChildren.findLast(
    (child) => child.state === 'fail' && child.st !== undefined
  )
  const exitCode =
    effectiveState === 'failed'
      ? (failingChild?.st ?? lastChild?.st)
      : effectiveState === 'completed'
        ? lastChild?.st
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
  return `${text.slice(0, MAX_STEP_COMMAND_CHARS - 1)}…`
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
          ? Buffer.from(unit.source, 'utf8')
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
