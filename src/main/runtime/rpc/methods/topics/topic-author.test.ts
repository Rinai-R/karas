import { describe, expect, it, vi } from 'vitest'
import {
  formatOrcaSessionAddress,
  type OrcaSessionId
} from '../../../../../shared/agent-session/identity/orca-session-address'
import type { OrchestrationSessionCaller } from '../../../orchestration/addressing/orchestration-caller-identity'
import type { OrchestrationCompatibilityCallerAuthority } from '../../../orchestration/terminal-authority/orchestration-compatibility-authority'
import { topicAuthorOf, type TopicAuthorContext } from './topic-methods'

const { botChat, workerChat } = await vi.hoisted(async () => {
  const { randomUUID } = await import('node:crypto')
  const { createOrcaSessionId } =
    await import('../../../../../shared/agent-session/identity/orca-session-address')
  return { botChat: createOrcaSessionId(randomUUID), workerChat: createOrcaSessionId(randomUUID) }
})

vi.mock('../../../../bots/bot-session-tabs', () => ({
  botOfSession: (_bots: unknown, sessionId: string) =>
    sessionId === botChat ? { id: 'bot-lead' } : null
}))

vi.mock('../../../../bots/bot-home-terminal', () => ({
  findBotTerminalOwner: (_runtime: unknown, handle: string) =>
    handle === 'term_home' ? { botId: 'bot-lead', generation: 3, incarnation: 'active' } : null
}))

function sessionCaller(sessionId: OrcaSessionId): OrchestrationSessionCaller {
  return {
    address: formatOrcaSessionAddress(sessionId),
    terminalHandle: null,
    paneKey: null,
    orcaSessionId: sessionId,
    sessionId,
    workspaceId: 'ws'
  }
}

function ctx(
  overrides: Partial<Omit<TopicAuthorContext, 'runtime'>> & {
    attested?: OrchestrationCompatibilityCallerAuthority
  } = {}
): TopicAuthorContext {
  const { attested = null, ...rest } = overrides
  return {
    orchestrationCaller: undefined,
    orchestrationCompatibilityEvidence: undefined,
    caller: { kind: 'local-cli' },
    plugin: undefined,
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the author lookup uses only these members and the terminal binding above.
    runtime: {
      bots: { list: () => [] },
      verifyOrchestrationCompatibilityCaller: () => attested
    } as unknown as TopicAuthorContext['runtime'],
    ...rest
  }
}

describe('who a Topic post is from', () => {
  it('names a bot by its own chat and any other session as a worker', () => {
    expect(topicAuthorOf(ctx({ orchestrationCaller: sessionCaller(botChat) }))).toEqual({
      kind: 'bot',
      id: 'bot-lead'
    })
    expect(topicAuthorOf(ctx({ orchestrationCaller: sessionCaller(workerChat) }))).toEqual({
      kind: 'worker',
      id: formatOrcaSessionAddress(workerChat)
    })
  })

  it('names a terminal worker only when its launch token attests the terminal', () => {
    const attested: OrchestrationCompatibilityCallerAuthority = {
      terminalHandle: 'term_w1',
      paneKey: 'tab:1',
      processIncarnation: 'p',
      launchTokenHash: 'h',
      hostScope: { kind: 'local', hostId: 'local' }
    }
    expect(topicAuthorOf(ctx({ attested }))).toEqual({ kind: 'worker', id: 'term_w1' })
  })

  it('uses Bot identity only for the verified process that owns the Home', () => {
    const attested: OrchestrationCompatibilityCallerAuthority = {
      terminalHandle: 'term_home',
      paneKey: 'tab:2',
      processIncarnation: 'active',
      launchTokenHash: 'h',
      hostScope: { kind: 'local', hostId: 'local' }
    }
    expect(topicAuthorOf(ctx({ attested }))).toEqual({ kind: 'bot', id: 'bot-lead' })
    expect(topicAuthorOf(ctx({ attested: { ...attested, processIncarnation: 'old' } }))).toEqual({
      kind: 'worker',
      id: 'term_home'
    })
    const raw = ctx({ orchestrationCompatibilityEvidence: { terminalHandle: 'term_home' } })
    expect(() => topicAuthorOf(raw)).toThrow('no identity a Topic can name')
  })

  it('names the person from a window or phone, and refuses an unattested CLI or a plugin', () => {
    const person = { kind: 'human', id: 'human:owner' }
    expect(topicAuthorOf(ctx({ caller: { kind: 'desktop' } }))).toEqual(person)
    expect(topicAuthorOf(ctx({ caller: { kind: 'paired-device', deviceId: 'phone' } }))).toEqual(
      person
    )
    expect(() => topicAuthorOf(ctx())).toThrow('no identity a Topic can name')
    expect(() =>
      topicAuthorOf(ctx({ caller: { kind: 'desktop' }, plugin: { key: 'p', name: 'p' } }))
    ).toThrow('no identity a Topic can name')
  })
})
