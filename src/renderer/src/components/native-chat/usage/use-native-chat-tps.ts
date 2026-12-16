import { useEffect, useMemo, useRef, useState } from 'react'
import type { AgentSessionContextUsage } from '../../../../../shared/agent-session/conversation-context/agent-session-context-usage'
import type { AgentJournalRenderItem } from '../../../../../shared/agent-session/journal/agent-session-journal-types'
import type { NativeChatMessage } from '../../../../../shared/native-chat/native-chat-types'
import { rowsBesideStreamedText } from '../../../../../shared/agent-session/view/structured-agent-session-streamed-text-rows'
import {
  computeNativeChatTpsReading,
  liveContextUsageTps,
  selectTurnTpsReadings,
  type NativeChatTpsReading
} from './native-chat-tps'

const APPROX_CHARS_PER_TOKEN = 4
const MIN_STREAM_CHARS = 32
const MIN_STREAM_SECONDS = 0.4
const IDLE_PAUSE_CAP_MS = 2_500

function assistantOutputCharCount(messages: readonly NativeChatMessage[]): number {
  let total = 0
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index]!
    if (message.role === 'user') {
      break
    }
    if (message.role !== 'assistant' && message.role !== 'reasoning') {
      continue
    }
    for (const block of message.blocks) {
      if (block.type === 'text') {
        total += block.text.length
      }
    }
  }
  return total
}

type StreamTracker = {
  turnStart: number | null
  lastChars: number
  lastTickMs: number
  activeMs: number
  charCount: number
}

type StreamedTpsState = {
  turnAnchor: number
  reading: NativeChatTpsReading
}

export type NativeChatSessionTps = {
  current: NativeChatTpsReading | null
  byTurnKey: ReadonlyMap<string, NativeChatTpsReading>
}

export function useNativeChatSessionTps(args: {
  journalItems: readonly AgentJournalRenderItem[]
  messages: readonly NativeChatMessage[]
  liveContextUsage?: AgentSessionContextUsage | null
  isWorking: boolean
  workingStartedAt: number | null
}): NativeChatSessionTps {
  const { journalItems, messages, liveContextUsage, isWorking, workingStartedAt } = args
  const rows = rowsBesideStreamedText(journalItems)
  const settled = useMemo(() => selectTurnTpsReadings(rows), [rows])
  const [streamed, setStreamed] = useState<StreamedTpsState | null>(null)
  const trackerRef = useRef<StreamTracker>({
    turnStart: null,
    lastChars: 0,
    lastTickMs: 0,
    activeMs: 0,
    charCount: 0
  })

  const turnChars = isWorking ? assistantOutputCharCount(messages) : 0

  useEffect(() => {
    const tracker = trackerRef.current
    if (!isWorking) {
      tracker.turnStart = null
      return
    }
    const now = Date.now()
    const turnAnchor = workingStartedAt ?? now
    if (tracker.turnStart !== turnAnchor) {
      tracker.turnStart = turnAnchor
      tracker.lastChars = turnChars
      tracker.lastTickMs = now
      tracker.activeMs = 0
      tracker.charCount = 0
      return
    }
    const deltaChars = turnChars - tracker.lastChars
    if (deltaChars <= 0) {
      return
    }
    const elapsedMs = Math.min(Math.max(0, now - tracker.lastTickMs), IDLE_PAUSE_CAP_MS)
    tracker.activeMs += elapsedMs > 0 ? elapsedMs : 50
    tracker.lastChars = turnChars
    tracker.lastTickMs = now
    tracker.charCount += deltaChars
    const activeSeconds = tracker.activeMs / 1000
    if (tracker.charCount < MIN_STREAM_CHARS || activeSeconds < MIN_STREAM_SECONDS) {
      return
    }
    const next = computeNativeChatTpsReading({
      outputTokens: tracker.charCount / APPROX_CHARS_PER_TOKEN,
      durationSeconds: activeSeconds,
      estimated: true,
      live: true
    })
    if (next) {
      setStreamed({ turnAnchor, reading: next })
    }
  }, [isWorking, turnChars, workingStartedAt])

  const streamedEstimate = useMemo((): NativeChatTpsReading | null => {
    if (!streamed) {
      return null
    }
    if (isWorking && workingStartedAt !== null && streamed.turnAnchor !== workingStartedAt) {
      return null
    }
    return streamed.reading.live === isWorking
      ? streamed.reading
      : { ...streamed.reading, live: isWorking }
  }, [isWorking, streamed, workingStartedAt])

  const liveExact = useMemo(
    () =>
      isWorking
        ? liveContextUsageTps(
            liveContextUsage,
            workingStartedAt,
            liveContextUsage?.used?.capturedAt ?? 0
          )
        : null,
    [isWorking, liveContextUsage, workingStartedAt]
  )

  const current = isWorking
    ? (liveExact ?? streamedEstimate ?? settled.latest)
    : (settled.latest ?? streamedEstimate)

  return useMemo(() => ({ current, byTurnKey: settled.byTurnKey }), [current, settled.byTurnKey])
}

export function useStructuredAgentSessionTps(
  source: {
    transcriptItems: readonly AgentJournalRenderItem[]
    messages: readonly NativeChatMessage[]
  },
  transportState: {
    liveContextUsage?: AgentSessionContextUsage | null
    turnTiming: { workingStartedAt: number | null }
  },
  isWorking: boolean
): NativeChatSessionTps {
  return useNativeChatSessionTps({
    journalItems: source.transcriptItems,
    messages: source.messages,
    liveContextUsage: transportState.liveContextUsage,
    isWorking,
    workingStartedAt: transportState.turnTiming.workingStartedAt
  })
}
