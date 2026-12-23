import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createHookListenerState } from '../../../../../shared/agent-hook-listener/listener-state'
import { normalizeHookPayload } from '../../../../../shared/agent-hook-listener/normalization/normalize-hook-payload'
import { buildRelayHookEnvelope } from '../../../../../wsl-guest/agent-hooks/publication/agent-hook-envelope-build'
import { AgentHookServer } from '../../agent-hook-server'
import { buildBody, PANE } from '../server.test-fixtures'

vi.mock('../../../../telemetry/client', () => ({ track: vi.fn() }))
vi.mock('../../../../telemetry/cohort-classifier', () => ({ getCohortAtEmit: () => ({}) }))

// A WSL or SSH pane's hooks reach the host through its relay, which normalizes them first.
describe('a relayed Claude pane’s end hook', () => {
  let server: AgentHookServer
  let userDataPath: string
  const relay = createHookListenerState()

  beforeEach(async () => {
    userDataPath = mkdtempSync(join(tmpdir(), 'karas-relayed-quit-'))
    server = new AgentHookServer()
    await server.start({ env: 'production', userDataPath })
    server.setTerminalPaneLifecycle({
      isStopping: () => false,
      isPlaced: () => true
    })
    relayHook({ hook_event_name: 'UserPromptSubmit', prompt: 'task' })
    expect(server.paneAgentIdentity(PANE)?.ended).toBe(false)
  })

  afterEach(() => {
    server.stop()
    rmSync(userDataPath, { recursive: true, force: true })
  })

  const agentProcess = JSON.stringify({ pid: 4242, platform: 'linux', startTime: '100' })
  function relayHook(fields: Record<string, unknown>): void {
    const body = buildBody({ session_id: 'wsl-session', ...fields }, { agentProcess })
    const event = normalizeHookPayload(relay, 'claude', body, 'production')
    if (!event) {
      throw new Error(`no relayed event for ${String(fields.hook_event_name)}`)
    }
    server.ingestRemote(buildRelayHookEnvelope(event, 'claude'), 'wsl:Ubuntu')
  }

  it.each(['prompt_input_exit', 'other'])('ends process presence on %s', (reason) => {
    relayHook({ hook_event_name: 'SessionEnd', reason })
    expect(server.paneAgentIdentity(PANE)?.ended).toBe(true)
  })
})
