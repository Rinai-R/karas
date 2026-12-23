import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, expect, vi } from 'vitest'
import type { AcpDialect } from '../acp-dialects/acp-dialect'
import { CURSOR_LAUNCH_SPEC } from '../../cursor/cursor-acp-launch-spec'
import { createQueuedMessageTestRig } from '../../native-chat/agent-session-wire/host/testing/structured-agent-session-queued-message-rig.test-fixture'
import { eventually } from '../../native-chat/agent-session-wire/host/testing/structured-agent-session-queued-message-rig-provider.test-fixture'
import type { StructuredAgentSessionHost } from '../../native-chat/agent-session-wire/host/structured-agent-session-host'
import { HOST_TEST_SESSION } from '../../native-chat/agent-session-wire/host/testing/structured-agent-session-host-test-data.test-fixture'
import { StructuredAgentSessionAdapterRouter } from '../../native-chat/agent-session-wire/providers/structured-agent-session-adapter-router'
import { StructuredAgentRegistry } from '../../native-chat/agent-session-wire/providers/structured-agent-registry'
import type { AgentMessageSource } from '../../../shared/agent-session/journal/agent-session-message-source'
import { agentJournalSubmissionKey } from '../../../shared/agent-session/journal/agent-session-journal-item-key'
import { acpLaunchSpecFor } from '../launch/acp-launch-registry'
import { FakeAcpChild } from '../process/testing/acp-scripted-connection.test-fixture'
import { AcpScriptedAgent } from '../process/testing/acp-scripted-agent.test-support'
import { acpStructuredAgentDefinition } from './acp-structured-agent-definitions'
import { AcpStructuredSessionAdapter } from './acp-structured-session-adapter'

const MAIL: AgentMessageSource = {
  kind: 'agent',
  senders: [],
  orchestration: { message: 'mail-notice', mailbox: 'term_sender', dispatchId: null, messages: [] }
}
export const EXTENSION = '_session/steering'
export const PROMPT = 'session/prompt'
export const CANCEL = 'session/cancel'
export const SESSION = 'native-session'
export const MAIL_TEXT = 'Follow the coordinator instructions.'
export const STEERING = { steering: { supported: true } }
const disposals: (() => Promise<void>)[] = []

afterEach(async () => {
  for (const dispose of disposals.splice(0)) {
    await dispose()
  }
})

export async function openChat(
  meta: unknown,
  provider: 'omp' | 'cursor' = 'omp',
  options: {
    dialect?: AcpDialect
    stopGraceMs?: number
    onClose?: (child: FakeAcpChild) => Promise<boolean>
  } = {}
) {
  const spec = {
    ...(provider === 'omp' ? acpLaunchSpecFor('omp')! : CURSOR_LAUNCH_SPEC),
    ...(options.dialect ? { dialect: options.dialect } : {}),
    resumePreference: 'resume' as const
  }
  const agentsList: AcpScriptedAgent[] = []
  const makeAgent = () => {
    const next = new AcpScriptedAgent()
    next.on('initialize', (request) =>
      next.reply(request, {
        protocolVersion: 1,
        ...(provider === 'omp'
          ? { agentInfo: { name: 'omp', title: 'omp', version: '19.1.0' } }
          : {}),
        agentCapabilities: { sessionCapabilities: { resume: {} } },
        ...(meta === undefined ? {} : { _meta: meta })
      })
    )
    const models = { currentModelId: 'm', availableModels: [{ modelId: 'm', name: 'M' }] }
    next.on('session/new', (r) => next.reply(r, { sessionId: SESSION, models }))
    next.on('session/resume', (r) => next.reply(r, { sessionId: SESSION, models }))
    agentsList.push(next)
    return next
  }
  const agent = makeAgent()
  const resume = (id?: string) =>
    id ? { sessionId: id, key: id, mayBeUnsaved: async () => false, lossKeys: [] } : null
  const launch = async (input?: {
    identity?: { providerHandle?: { nativeId: string } | null }
  }) => ({
    spec,
    command: spec.command,
    prefixArgs: [],
    args: [],
    cwd: tmpdir(),
    env: {},
    envToDelete: [],
    fullAccess: false,
    resume: resume(input?.identity?.providerHandle?.nativeId)
  })
  let host: StructuredAgentSessionHost | undefined
  let connectCount = 0
  const adapter = new AcpStructuredSessionAdapter({
    spec,
    resolveLaunch: launch,
    readLaunch: () => launch(),
    dataDirectory: tmpdir(),
    readProcessStartTime: async () => 1,
    stopGraceMs: options.stopGraceMs ?? 4_000,
    connect: (input, connectOptions) => {
      const child = new FakeAcpChild(
        input,
        connectOptions,
        connectCount++ === 0 ? agent : makeAgent()
      )
      if (options.onClose) {
        child.proveClose = () => options.onClose!(child)
      }
      return child
    },
    onDispatchSettledLate: (settlement) => host?.settleLateDispatch(settlement),
    onEvent: (event) => host?.handleAdapterEvent(event)
  })
  const agents = new StructuredAgentRegistry([
    { definition: acpStructuredAgentDefinition(spec), adapter }
  ])
  const router = new StructuredAgentSessionAdapterRouter(agents, () => adapter.closeAll())
  const rig = await createQueuedMessageTestRig({
    attach: {
      provider,
      agent: provider,
      providerHandle: undefined,
      accountHome: {
        variable: provider === 'omp' ? 'PI_CODING_AGENT_DIR' : 'CURSOR_CONFIG_DIR',
        path: join(tmpdir(), 'agent-account')
      }
    },
    hostDeps: { agents, adapter: router }
  })
  host = rig.host
  disposals.push(async () => {
    await router.closeAll()
    await rig.dispose()
    agentsList.forEach((scripted) => scripted.close())
  })
  const request = async (method: string, index = 0, target = agent, timeout?: number) => {
    const frames = () => target.frames.filter((frame) => frame.method === method)
    await vi.waitFor(
      () => expect(frames(), JSON.stringify(target.frames)).toHaveLength(index + 1),
      timeout ? { timeout } : undefined
    )
    return frames()[index]!
  }
  const send = rig.send('Keep working.')
  expect(await send.result).toMatchObject({ ok: true })
  const first = await request(PROMPT)
  await eventually(async () => {
    expect(await rig.submission(send.id)).toMatchObject({ dispatchState: 'accepted' })
  })
  const finish = async (
    stopReason: 'end_turn' | 'cancelled' = 'end_turn',
    usage?: {
      inputTokens: number
      outputTokens: number
      totalTokens: number
      cachedReadTokens?: number
    }
  ) => {
    agent.reply(first, { stopReason, ...(usage ? { usage } : {}) })
    await eventually(async () => {
      const history = await rig.host.history({ sessionId: HOST_TEST_SESSION, direction: 'tail' })
      expect(history).toMatchObject({
        ok: true,
        page: {
          items: expect.arrayContaining([
            expect.objectContaining({
              body: expect.objectContaining({
                kind: 'turn',
                userItemId: agentJournalSubmissionKey(send.id),
                state: stopReason === 'end_turn' ? 'completed' : 'interrupted'
              })
            })
          ])
        }
      })
    })
  }
  const mail = async () => {
    const result = await rig.send(MAIL_TEXT, 'queue-if-active', { internal: true, from: MAIL })
      .result
    if (!result.ok || !('queued' in result.value)) {
      throw new Error(`Expected a mail card: ${JSON.stringify(result)}`)
    }
    return result.value.queued.messageId
  }
  const submissions = async (draft: string) => {
    await rig.host.history({ sessionId: HOST_TEST_SESSION, direction: 'tail' })
    const journal = rig.host.collaboratorsForTests().sessions.get(HOST_TEST_SESSION)!.journal
    return (await journal.reads.input({ kind: 'linked-to', messageId: draft })).submissions
  }
  // The chat's turn rows, oldest first, once `count` of them have ended.
  const endedTurns = async (count: number) => {
    const read = async () => {
      const history = await rig.host.history({ sessionId: HOST_TEST_SESSION, direction: 'tail' })
      return (history.ok ? history.page.items : []).flatMap((item) =>
        item.body.kind === 'turn' ? [item.body] : []
      )
    }
    await eventually(async () => {
      expect((await read()).filter((turn) => turn.state !== 'running')).toHaveLength(count)
    })
    return read()
  }
  const methods = () =>
    agent.frames
      .map(({ method }) => method)
      .filter((method) => method === PROMPT || method === CANCEL || method === EXTENSION)
  return {
    rig,
    agent,
    agentsList,
    adapter,
    request,
    finish,
    mail,
    submissions,
    methods,
    send,
    first,
    endedTurns
  }
}
