import { createServer } from 'node:http'
import { afterEach, expect, it } from 'vitest'
import { setAgentHookTopicContext } from './agent-hook-topic-context'
import {
  AGENT_TOOL_DECISION_HEADER,
  CLAUDE_PRE_TOOL_USE_DECISION,
  respondAfterAgentToolPluginHooks
} from './agent-tool-plugin-hooks'

afterEach(() => {
  setAgentHookTopicContext(null)
})

/** One hook post through the real responder; what Claude Code's script would print. */
async function post(
  hookEventName: string,
  decides: boolean
): Promise<{ status: number; body: string }> {
  const server = createServer((req, res) => {
    void respondAfterAgentToolPluginHooks(res, 'claude', {}, req.headers, {
      paneKey: 'tab-1:leaf-1',
      worktreeId: 'wt-1',
      hookEventName
    })
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  try {
    const address = server.address()
    if (!address || typeof address !== 'object') {
      throw new Error('Expected a TCP address')
    }
    const response = await fetch(`http://127.0.0.1:${address.port}/hook/claude`, {
      method: 'POST',
      headers: decides ? { [AGENT_TOOL_DECISION_HEADER]: CLAUDE_PRE_TOOL_USE_DECISION } : {},
      body: '{}'
    })
    return { status: response.status, body: await response.text() }
  } finally {
    server.close()
  }
}

it('gives a due Topic note to Claude Code before its next tool call, once', async () => {
  const told: string[] = []
  let due = true
  setAgentHookTopicContext({
    note: async () =>
      due
        ? { text: '[Karas Topics] 1 new', commit: () => ((due = false), told.push('note')) }
        : null,
    personSpoke: () => told.push('prompt'),
    compacted: () => told.push('compact')
  })

  const first = await post('PreToolUse', true)
  expect(first.status).toBe(200)
  expect(JSON.parse(first.body)).toEqual({
    hookSpecificOutput: { hookEventName: 'PreToolUse', additionalContext: '[Karas Topics] 1 new' }
  })
  // Told once: the next tool call carries nothing.
  expect((await post('PreToolUse', true)).status).toBe(204)
  // A post that prints nothing (no decision header) never takes the note.
  due = true
  expect((await post('PreToolUse', false)).status).toBe(204)
  await post('UserPromptSubmit', false)
  await post('PostCompact', false)
  expect(told).toEqual(['note', 'prompt', 'compact'])
})
