import { describe, expect, it } from 'vitest'
import { SharedToolProcessSession, sharedToolProcessCaller } from './shared-tool-process-callers'
import { pinProviderRelayFront } from '../../../provider-relay/provider-relay-front-pins'

const SEALED = {
  PATH: '/usr/bin',
  KARAS_AGENT_SESSION_ID: 'chat-a',
  KARAS_TERMINAL_HANDLE: 'structworker_a',
  KARAS_BOT_TOOLS_TOKEN: 'bot-a-secret',
  KARAS_STRUCTURED_SESSION: '1',
  KARAS_USER_DATA_PATH: '/karas-data',
  KARAS_CLI_COMMAND: '/karas-data/cli/bin/karas',
  KARAS_ENVIRONMENT: ''
}

function launched(sealed: Readonly<Record<string, string>> = SEALED, visualsPrompt?: string) {
  const writes: Record<string, string | null>[] = []
  const withdrawn: string[] = []
  const session = SharedToolProcessSession.forLaunch(
    {
      sharedToolProcess: {
        publishSessionEnv: async ({ providerSessionId, values }) => {
          writes.push({ ...values })
          return async () => {
            withdrawn.push(providerSessionId)
          }
        }
      }
    },
    sealed,
    undefined,
    visualsPrompt
  )!
  return { session, writes, withdrawn }
}

describe('SharedToolProcessSession', () => {
  it('gives tools only a token, which names its chat until the chat ends', async () => {
    const { session, writes, withdrawn } = launched()
    await session.publishFor({ link: { handle: { nativeId: 'hermes-1' } } })
    const tools = writes[0]
    // The shared process's own copy of any chat's identity is unset, and none reaches it.
    expect(tools).toMatchObject({
      KARAS_AGENT_SESSION_ID: null,
      KARAS_TERMINAL_HANDLE: null,
      KARAS_BOT_TOOLS_TOKEN: null,
      KARAS_STRUCTURED_SESSION: '1',
      KARAS_USER_DATA_PATH: '/karas-data',
      KARAS_CLI_COMMAND: '/karas-data/cli/bin/karas',
      KARAS_ENVIRONMENT: ''
    })
    expect(Object.values(tools)).not.toContain('bot-a-secret')
    expect(tools.PATH).toBeUndefined()
    const token = tools.KARAS_AGENT_SESSION_TOOL_TOKEN!
    expect(sharedToolProcessCaller(token)).toEqual({
      KARAS_AGENT_SESSION_ID: 'chat-a',
      KARAS_TERMINAL_HANDLE: 'structworker_a',
      KARAS_BOT_TOOLS_TOKEN: 'bot-a-secret'
    })
    expect(sharedToolProcessCaller(`${token}x`)).toBeNull()

    session.end()
    expect(sharedToolProcessCaller(token)).toBeNull()
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(withdrawn).toEqual(['hermes-1'])
  })

  it('withdraws a publish that lands after the chat ended', async () => {
    const { session, withdrawn } = launched()
    const publish = session.publishFor({ link: { handle: { nativeId: 'hermes-1' } } })
    session.end()
    await publish
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(withdrawn).toEqual(['hermes-1'])
  })

  it('keeps an earlier overlapping launch caller until that launch ends', async () => {
    const firstSealed = { ...SEALED, KARAS_AGENT_SESSION_SPAWN_TOKEN: 'spawn-1' }
    const secondSealed = { ...SEALED, KARAS_AGENT_SESSION_SPAWN_TOKEN: 'spawn-2' }
    const first = launched(firstSealed)
    const second = launched(secondSealed)
    await first.session.publishFor({ link: { handle: { nativeId: 'first' } } })
    await second.session.publishFor({ link: { handle: { nativeId: 'second' } } })
    pinProviderRelayFront({ chatKey: 'chat-a', spawnToken: 'spawn-1' }, 'daemon-a')
    expect(first.session.keepWith('chat-a', 'owner')).toBe(true)
    first.session.started()
    pinProviderRelayFront({ chatKey: 'chat-a', spawnToken: 'spawn-2' }, 'daemon-b')
    expect(second.session.keepWith('chat-a', 'owner')).toBe(true)
    second.session.started()
    const firstToken = first.writes[0].KARAS_AGENT_SESSION_TOOL_TOKEN!
    expect(sharedToolProcessCaller(firstToken)).toMatchObject({
      KARAS_AGENT_SESSION_ID: 'chat-a'
    })
    first.session.end()
    expect(sharedToolProcessCaller(firstToken)).toBeNull()
    second.session.end()
  })

  it('publishes per-session KARAS_CHAT_SCRATCH_DIR and visuals prompt, or null when visuals are off', async () => {
    const sealedWithVisuals = { ...SEALED, KARAS_CHAT_SCRATCH_DIR: '/karas-data/chat-scratch/abc' }
    const { session, writes } = launched(sealedWithVisuals, '## Inline visuals\nRead SKILL.md')
    await session.publishFor({ link: { handle: { nativeId: 'hermes-visuals' } } })
    expect(writes[0]).toMatchObject({
      KARAS_CHAT_SCRATCH_DIR: '/karas-data/chat-scratch/abc',
      orcaVisualsPrompt: '## Inline visuals\nRead SKILL.md'
    })
    session.end()

    const { session: noVisuals, writes: noVisualsWrites } = launched(SEALED)
    await noVisuals.publishFor({ link: { handle: { nativeId: 'hermes-no-visuals' } } })
    expect(noVisualsWrites[0].KARAS_CHAT_SCRATCH_DIR).toBeNull()
    expect(noVisualsWrites[0].orcaVisualsPrompt).toBeUndefined()
    noVisuals.end()
  })
})
