import type { AgentSessionContextUsage } from '../../../../../shared/agent-session/conversation-context/agent-session-context-usage'
import type { AgentJournalRenderItem } from '../../../../../shared/agent-session/journal/agent-session-journal-types'
import { readAgentJournalTurn } from '../../../../../shared/agent-session/lifecycle/records/agent-session-turn-record'
import { isAgentSessionContextClear } from '../../../../../shared/agent-session/conversation-context/agent-session-context-clear'

export type NativeChatTpsReading = {
  tokensPerSecond: number
  outputTokens: number
  durationSeconds: number
  estimated: boolean
  live: boolean
}

const MIN_DURATION_SECONDS = 0.25
const MAX_SANE_TPS = 10_000

export function computeNativeChatTpsReading(args: {
  outputTokens: number
  durationSeconds: number
  estimated: boolean
  live: boolean
}): NativeChatTpsReading | null {
  const { outputTokens, durationSeconds, estimated, live } = args
  if (
    !Number.isFinite(outputTokens) ||
    !Number.isFinite(durationSeconds) ||
    outputTokens <= 0 ||
    durationSeconds < MIN_DURATION_SECONDS
  ) {
    return null
  }
  const tokensPerSecond = outputTokens / durationSeconds
  if (!Number.isFinite(tokensPerSecond) || tokensPerSecond <= 0 || tokensPerSecond > MAX_SANE_TPS) {
    return null
  }
  return {
    tokensPerSecond,
    outputTokens: Math.round(outputTokens),
    durationSeconds,
    estimated,
    live
  }
}

function turnDurationSeconds(
  turn: NonNullable<ReturnType<typeof readAgentJournalTurn>>,
  capturedAt: number | undefined
): number | null {
  if (
    typeof turn.durationMs === 'number' &&
    Number.isFinite(turn.durationMs) &&
    turn.durationMs > 0
  ) {
    return turn.durationMs / 1000
  }
  if (
    typeof turn.startedAt === 'number' &&
    typeof turn.completedAt === 'number' &&
    turn.completedAt > turn.startedAt
  ) {
    return (turn.completedAt - turn.startedAt) / 1000
  }
  if (
    typeof turn.startedAt === 'number' &&
    typeof capturedAt === 'number' &&
    capturedAt > turn.startedAt
  ) {
    return (capturedAt - turn.startedAt) / 1000
  }
  return null
}

export function selectTurnTpsReadings(journalItems: readonly AgentJournalRenderItem[]): {
  byTurnKey: ReadonlyMap<string, NativeChatTpsReading>
  latest: NativeChatTpsReading | null
} {
  const byTurnKey = new Map<string, NativeChatTpsReading>()
  let latest: NativeChatTpsReading | null = null
  for (const item of journalItems) {
    if (isAgentSessionContextClear(item.body)) {
      latest = null
      continue
    }
    const turn = readAgentJournalTurn(item.body)
    if (!turn) {
      continue
    }
    const used = turn.contextUsage?.used
    if (used?.kind !== 'estimate' || used.usage.outputTokens <= 0) {
      continue
    }
    const durationSeconds = turnDurationSeconds(turn, used.capturedAt)
    if (durationSeconds === null) {
      continue
    }
    const reading = computeNativeChatTpsReading({
      outputTokens: used.usage.outputTokens,
      durationSeconds,
      estimated: false,
      live: turn.state === 'running'
    })
    if (!reading) {
      continue
    }
    const turnKey = turn.userItemId ?? item.itemId
    byTurnKey.set(turnKey, reading)
    latest = reading
  }
  return { byTurnKey, latest }
}

export function liveContextUsageTps(
  liveContextUsage: AgentSessionContextUsage | null | undefined,
  workingStartedAt: number | null | undefined,
  nowMs: number
): NativeChatTpsReading | null {
  const used = liveContextUsage?.used
  if (used?.kind !== 'estimate' || used.usage.outputTokens <= 0) {
    return null
  }
  if (
    typeof workingStartedAt !== 'number' ||
    !Number.isFinite(workingStartedAt) ||
    workingStartedAt <= 0
  ) {
    return null
  }
  const endMs = Math.max(used.capturedAt, nowMs)
  const durationSeconds = (endMs - workingStartedAt) / 1000
  return computeNativeChatTpsReading({
    outputTokens: used.usage.outputTokens,
    durationSeconds,
    estimated: false,
    live: true
  })
}

export function formatNativeChatTps(reading: NativeChatTpsReading): string {
  const prefix = reading.estimated ? '~' : ''
  const rounded =
    reading.tokensPerSecond >= 10
      ? String(Math.round(reading.tokensPerSecond))
      : reading.tokensPerSecond.toFixed(1)
  return `${prefix}${rounded} tok/s`
}
