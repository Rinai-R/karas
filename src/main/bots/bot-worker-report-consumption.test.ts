import { afterEach, beforeEach, expect, it } from 'vitest'
import { agentSessionFailureFact } from '../../shared/agent-session/failures/agent-session-failure'
import { agentSessionFailureWords } from '../../shared/agent-session/failures/agent-session-failure-words'
import type { AgentJournalMessageItem } from '../../shared/agent-session/journal/agent-session-journal-types'
import type { OrchestrationMailMessage } from '../../shared/agent-session/journal/agent-session-message-source'
import { agentSessionSendBodyFingerprint } from '../../shared/agent-session/requests/structured-agent-session-send-mutation'
import type { AgentSessionJournal } from '../native-chat/agent-session-journal/journal-store'
import { openAgentSessionJournal } from '../native-chat/agent-session-journal/journal-store-factory'
import { setStructuredAgentSessionHost } from '../native-chat/agent-session-wire/host/structured-agent-session-registry'
import {
  createRestTestRig,
  type RestTestRig
} from '../native-chat/agent-session-wire/host/testing/structured-agent-session-rest-test-rig.test-fixture'
import {
  closeTestAgentSessionDatabase,
  openTestAgentSessionDatabase
} from '../runtime/agent-session/records/agent-session-record-store-test-harness'
import { acceptedWorkerHomeChat, consumedWorkerReport } from './bot-worker-report-consumption'

const sessionId = 'original-chat'
const report = { messageId: 'report', runId: 'run', from: 'dispatch:worker' }
const whole: OrchestrationMailMessage = {
  ...report,
  content: { subject: [7, 13], body: [14, 25] }
}

function mail(...messages: OrchestrationMailMessage[]): AgentJournalMessageItem {
  return {
    kind: 'message',
    role: 'user',
    blocks: [{ type: 'text', text: 'Update\nFailed\nretry later' }],
    from: {
      kind: 'agent',
      senders: [],
      orchestration: { message: 'mail-notice', mailbox: 'run:run', dispatchId: null, messages }
    }
  }
}

let rig: RestTestRig
let journal: AgentSessionJournal

beforeEach(async () => {
  rig = await createRestTestRig()
  setStructuredAgentSessionHost(rig.host)
  journal = await openAgentSessionJournal({
    database: rig.host.deps.journalDatabase,
    identity: {
      sessionId,
      workspaceId: 'workspace',
      hostId: 'local',
      agent: 'test',
      providerHandle: null
    },
    now: () => rig.clock.now
  })
})

afterEach(async () => {
  setStructuredAgentSessionHost(null)
  await journal.close()
  await rig.dispose()
})

async function submit(clientMessageId: string, body: AgentJournalMessageItem, queuedId?: string) {
  await journal.appendSubmission(
    {
      clientMessageId,
      body,
      payloadFingerprint: agentSessionSendBodyFingerprint(sessionId, body),
      source: { kind: 'agent' },
      origin: 'host',
      fence: 1,
      handoverRecorded: true
    },
    queuedId ? { messageId: queuedId, expect: 'waiting' } : undefined
  )
  await journal.resolveDispatch({
    clientMessageId,
    fence: 1,
    state: 'pending',
    turnScope: { kind: 'thread' }
  })
}

const consumed = (operationId: string) => consumedWorkerReport(sessionId, operationId, 'report')

it('retains the acceptance time of a queued whole offer across a cold restart without opening the chat', async () => {
  const body = mail({ ...report, messageId: 'update', content: { subject: [0, 6] } }, whole)
  await journal.queuedMessages.insert({ messageId: 'offer', body })
  expect(await consumed('offer')).toBeNull()
  await submit('handoff', body, 'offer')
  expect(await consumed('offer')).toBeNull()
  rig.clock.now += 500
  const acceptedAt = rig.clock.now
  await journal.resolveDispatch({
    clientMessageId: 'handoff',
    state: 'accepted',
    providerIdentity: null,
    fence: 1
  })
  await journal.close()
  setStructuredAgentSessionHost(null)
  await closeTestAgentSessionDatabase(rig.root)
  const journalDatabase = await openTestAgentSessionDatabase(rig.root)
  rig.clock.now += 60_000
  setStructuredAgentSessionHost(await rig.restart({ journalDatabase }))

  expect(await consumed('offer')).toBe(acceptedAt)
  expect(await consumed('handoff')).toBeNull()
  expect(await consumedWorkerReport(sessionId, 'offer', 'missing')).toBeNull()
  expect(await consumedWorkerReport('other-chat', 'offer', 'report')).toBeNull()
  expect(rig.host.reads.openConversationCount()).toBe(0)
  expect(rig.host.agentRunning(sessionId)).toBe(false)
})

it('requires unambiguous whole content in the accepted direct submission', async () => {
  const offers = {
    pointer: mail(report),
    ambiguous: mail(whole, whole),
    truncated: mail({ ...report, content: { subject: [7, 13], body: [14, 28] } }),
    stopped: mail(whole),
    direct: mail(whole)
  }
  for (const [clientMessageId, body] of Object.entries(offers)) {
    await submit(clientMessageId, body)
    await journal.resolveDispatch({
      clientMessageId,
      state: 'accepted',
      providerIdentity: null,
      fence: 1,
      ...(clientMessageId === 'stopped' ? { notAnswered: 'stop' as const } : {})
    })
  }
  expect(await consumed('direct')).toBe(rig.clock.now)
  expect(await consumed('pointer')).toBeNull()
  expect(await consumed('ambiguous')).toBeNull()
  expect(await consumed('truncated')).toBeNull()
  expect(await consumed('stopped')).toBeNull()
})

it('matches a terminal-origin report against the full immutable Home Chat offer', async () => {
  await submit('home-offer', mail(whole))
  const expected = { runId: 'run', from: 'dispatch:worker', text: 'Update\nFailed\nretry later' }
  const read = (change: Partial<typeof expected>) =>
    acceptedWorkerHomeChat(sessionId, 'home-offer', 'report', { ...expected, ...change })
  expect(await read({})).toBeNull()
  await journal.resolveDispatch({
    clientMessageId: 'home-offer',
    state: 'accepted',
    fence: 1,
    providerIdentity: null
  })
  expect(await read({})).toBe(rig.clock.now)
  expect(await read({ text: 'Update\nFailed\nretry' })).toBeNull()
  expect(await read({ runId: 'replacement' })).toBeNull()
  expect(await read({ from: 'dispatch:other' })).toBeNull()
})

it('leaves rejected and unconfirmed handovers pending', async () => {
  await submit('rejected', mail(whole))
  await journal.resolveDispatch({
    clientMessageId: 'rejected',
    fence: 1,
    state: 'rejected',
    ...agentSessionFailureWords(agentSessionFailureFact('providerRejected'), {
      surface: 'rejection'
    })
  })
  await submit('unknown', mail(whole))
  await journal.resolveDispatch({ clientMessageId: 'unknown', fence: 1, state: 'unknown' })
  expect(await consumed('rejected')).toBeNull()
  expect(await consumed('unknown')).toBeNull()
})
