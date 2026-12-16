import { describe, expect, it } from 'vitest'
import type { AgentJournalRenderItem } from '../../../../../shared/agent-session/journal/agent-session-journal-types'
import {
  computeNativeChatTpsReading,
  formatNativeChatTps,
  liveContextUsageTps,
  selectTurnTpsReadings
} from './native-chat-tps'

function turnItem(args: {
  itemId: string
  userItemId?: string
  outputTokens: number
  durationMs?: number
  startedAt?: number
  completedAt?: number
  state?: 'running' | 'completed'
}): AgentJournalRenderItem {
  return {
    itemId: args.itemId,
    revision: 1,
    sequence: 1,
    observedAt: args.completedAt ?? 10_000,
    body: {
      kind: 'turn',
      turnId: args.itemId,
      userItemId: args.userItemId,
      state: args.state ?? 'completed',
      durationMs: args.durationMs,
      startedAt: args.startedAt,
      completedAt: args.completedAt,
      contextUsage: {
        used: {
          kind: 'estimate',
          capturedAt: args.completedAt ?? 10_000,
          usage: {
            inputTokens: 1_200,
            outputTokens: args.outputTokens,
            cacheCreationInputTokens: 0,
            cacheReadInputTokens: 0
          }
        }
      }
    }
  }
}

describe('computeNativeChatTpsReading and formatNativeChatTps', () => {
  it('computes and formats exact and estimated throughput readings', () => {
    const fast = computeNativeChatTpsReading({
      outputTokens: 640,
      durationSeconds: 10,
      estimated: false,
      live: false
    })
    expect(fast).not.toBeNull()
    expect(formatNativeChatTps(fast!)).toBe('64 tok/s')

    const slowEstimated = computeNativeChatTpsReading({
      outputTokens: 48,
      durationSeconds: 10,
      estimated: true,
      live: true
    })
    expect(formatNativeChatTps(slowEstimated!)).toBe('~4.8 tok/s')
  })

  it('rejects near-zero durations and invalid token counts', () => {
    expect(
      computeNativeChatTpsReading({
        outputTokens: 50,
        durationSeconds: 0.1,
        estimated: false,
        live: false
      })
    ).toBeNull()
    expect(
      computeNativeChatTpsReading({
        outputTokens: 0,
        durationSeconds: 5,
        estimated: false,
        live: false
      })
    ).toBeNull()
  })
})

const CONTEXT_CLEAR_ITEM: AgentJournalRenderItem = {
  itemId: 'clear',
  revision: 1,
  sequence: 2,
  observedAt: 15_000,
  body: {
    kind: 'status',
    text: 'Cleared context',
    contextClear: { operationId: 'op-1', afterFence: 1, clearedAt: 15_000 }
  }
}

describe('selectTurnTpsReadings', () => {
  it('maps settled turns by userItemId and clears latest across context clears', () => {
    const items: AgentJournalRenderItem[] = [
      turnItem({ itemId: 't1', userItemId: 'u1', outputTokens: 500, durationMs: 10_000 }),
      CONTEXT_CLEAR_ITEM,
      turnItem({
        itemId: 't2',
        userItemId: 'u2',
        outputTokens: 900,
        startedAt: 20_000,
        completedAt: 35_000
      })
    ]
    const result = selectTurnTpsReadings(items)
    expect(result.byTurnKey.get('u1')?.tokensPerSecond).toBe(50)
    expect(result.byTurnKey.get('u2')?.tokensPerSecond).toBe(60)
    expect(result.latest?.tokensPerSecond).toBe(60)
  })

  it('resets latest to null after a trailing context clear', () => {
    const items: AgentJournalRenderItem[] = [
      turnItem({ itemId: 't1', userItemId: 'u1', outputTokens: 400, durationMs: 8_000 }),
      CONTEXT_CLEAR_ITEM
    ]
    expect(selectTurnTpsReadings(items).latest).toBeNull()
  })
})

describe('liveContextUsageTps', () => {
  it('computes live throughput from liveContextUsage and workingStartedAt', () => {
    const reading = liveContextUsageTps(
      {
        used: {
          kind: 'estimate',
          capturedAt: 15_000,
          usage: {
            inputTokens: 800,
            outputTokens: 320,
            cacheCreationInputTokens: 0,
            cacheReadInputTokens: 0
          }
        }
      },
      10_000,
      15_000
    )
    expect(reading?.live).toBe(true)
    expect(reading?.estimated).toBe(false)
    expect(reading?.tokensPerSecond).toBe(64)
  })
})
