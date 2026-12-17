import { describe, expect, it } from 'vitest'
import { extractAcpToolExecutionMeta } from './acp-tool-raw-output'
import { AgentJournalItemBodySchema } from '../../../shared/agent-session/journal/agent-session-journal-schemas'
import { structuredAgentSessionToolCallBlock } from '../../../shared/agent-session/view/messages/structured-agent-session-tool-call-block'
import { fitOversizedItemToBudget } from '../../native-chat/agent-session-journal/journal-sql-continuation-payload'
import type { AgentJournalRenderItem } from '../../../shared/agent-session/journal/agent-session-journal-types'
import type { NativeChatCommandStep } from '../../../shared/native-chat/tools/native-chat-tool-identity'
import { AcpTimelineTranslator } from './acp-timeline-translator'

describe('extractAcpToolExecutionMeta', () => {
  it('preserves exitCode when durationMs is null or commandSteps is malformed', () => {
    expect(
      extractAcpToolExecutionMeta({
        exitCode: 1,
        durationMs: null,
        commandSteps: 'not-an-array'
      })
    ).toEqual({ exitCode: 1 })
  })

  it('preserves durationMs when exitCode is invalid', () => {
    expect(
      extractAcpToolExecutionMeta({
        exitCode: 'bad',
        durationMs: 120
      })
    ).toEqual({ durationMs: 120 })
  })
})

describe('commandSteps journal compatibility, settlement, and budget', () => {
  it('accepts unknown future step states in journal schema and maps them to pending on view projection', () => {
    const parsed = AgentJournalItemBodySchema.safeParse({
      kind: 'tool-call',
      name: 'Bash',
      input: { command: 'echo 1' },
      state: 'completed',
      commandSteps: [
        { command: 'echo 1', state: 'cancelled' },
        { command: 'echo 2', state: 'running' }
      ]
    })
    expect(parsed.success).toBe(true)
    if (!parsed.success || parsed.data.kind !== 'tool-call') {
      throw new Error('expected parsed tool-call')
    }
    const block = structuredAgentSessionToolCallBlock(
      {
        kind: 'tool-call',
        name: parsed.data.name,
        input: parsed.data.input,
        state: 'completed',
        // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: tests open-vocabulary runtime step state deserialized from journal
        commandSteps: parsed.data.commandSteps as NativeChatCommandStep[]
      },
      'item-1'
    )
    expect(block.commandSteps).toEqual([
      { command: 'echo 1', state: 'pending' },
      { command: 'echo 2', state: 'completed' }
    ])
  })

  it('settles carried-over running commandSteps when tool call completes or fails without a final trace', () => {
    const translator = new AcpTimelineTranslator({ sessionId: 's' })
    translator.openPrompt('p', 1)
    translator.notification(
      'session/update',
      {
        sessionId: 's',
        update: {
          sessionUpdate: 'tool_call',
          toolCallId: 'call-1',
          kind: 'execute',
          title: 'Bash',
          status: 'in_progress',
          rawOutput: {
            commandSteps: [
              { command: 'step 1', state: 'completed', durationMs: 10, exitCode: 0 },
              { command: 'step 2', state: 'running' }
            ]
          }
        }
      },
      2
    )
    const events = translator.notification(
      'session/update',
      {
        sessionId: 's',
        update: {
          sessionUpdate: 'tool_call_update',
          toolCallId: 'call-1',
          status: 'failed',
          rawOutput: { exitCode: 1 }
        }
      },
      3
    )
    const settled = events.find((e) => 'body' in e && e.body.kind === 'tool-call')
    expect(settled && 'body' in settled && settled.body.kind === 'tool-call').toBe(true)
    if (settled && 'body' in settled && settled.body.kind === 'tool-call') {
      expect(settled.body.commandSteps).toEqual([
        { command: 'step 1', state: 'completed', durationMs: 10, exitCode: 0 },
        { command: 'step 2', state: 'failed' }
      ])
    }
  })

  it('trims oversized commandSteps in fitOversizedItemToBudget to stay within maxBytes', () => {
    const item: AgentJournalRenderItem = {
      itemId: 'item-big',
      revision: 1,
      sequence: 1,
      observedAt: 1,
      body: {
        kind: 'tool-call',
        name: 'Bash',
        input: { command: 'big' },
        state: 'completed',
        commandSteps: Array.from({ length: 64 }, (_, i) => ({
          command: `step-${i}-${'中'.repeat(300)}`,
          state: 'completed' as const,
          durationMs: 10,
          exitCode: 0
        }))
      }
    }
    const maxBytes = 16_384
    const changed = fitOversizedItemToBudget(item, maxBytes)
    expect(changed).toBe(true)
    expect(Buffer.byteLength(JSON.stringify(item), 'utf8')).toBeLessThanOrEqual(maxBytes)
  })
})
