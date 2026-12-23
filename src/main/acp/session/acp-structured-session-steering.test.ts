import { describe, expect, it, vi } from 'vitest'
import { ANTIGRAVITY_ACP_DIALECT } from '../acp-dialects/antigravity-dialect'
import { eventually } from '../../native-chat/agent-session-wire/host/testing/structured-agent-session-queued-message-rig-provider.test-fixture'
import { HOST_TEST_SESSION } from '../../native-chat/agent-session-wire/host/testing/structured-agent-session-host-test-data.test-fixture'
import { connectorReplyTurnOutcome } from '../../../shared/agent-session/journal/journal-connector-reply-turn'
import { agentJournalSubmissionKey } from '../../../shared/agent-session/journal/agent-session-journal-item-key'
import { tick } from '../process/testing/acp-scripted-agent.test-support'
import {
  openChat,
  EXTENSION,
  PROMPT,
  CANCEL,
  SESSION,
  MAIL_TEXT,
  STEERING
} from './acp-steering-chat.test-fixture'

describe('ACP orchestration mail steering', () => {
  it('keeps the upstream error across steering and a generic prompt rejection, then recovers', async () => {
    const chat = await openChat(STEERING)
    const retry = { sessionId: SESSION, attempt: 1 }
    chat.agent.notify('_omp/retry/start', {
      ...retry,
      maxAttempts: 3,
      delayMs: 1000,
      errorMessage: '502 EOF'
    })
    await chat.rig.send('Continue with the new model').result
    chat.agent.reply(await chat.request(EXTENSION), { outcome: 'injected', queue: 'steering' })
    chat.agent.notify('_omp/retry/end', { ...retry, success: false, finalError: '502 EOF' })
    chat.agent.fail(chat.first, -32603, 'Internal error: Provider request failed')
    expect((await chat.endedTurns(1))[0]?.outcome).toBe('failure')
    await chat.rig.send('Try again').result
    chat.agent.reply(await chat.request(PROMPT, 1), { stopReason: 'end_turn' })
    expect((await chat.endedTurns(2))[1]?.outcome).toBe('success')
    const history = await chat.rig.host.history({ sessionId: HOST_TEST_SESSION, direction: 'tail' })
    expect(
      history.ok &&
        history.page.items.flatMap(({ body }) =>
          body.kind === 'status' && body.tone === 'error' ? [body.text] : []
        )
    ).toEqual(['502 EOF'])
  })
  it('settles an injected card once and places its original message in the running turn', async () => {
    const chat = await openChat(STEERING)
    const draft = await chat.mail()
    const steer = await chat.request(EXTENSION)
    expect(steer.params).toEqual({
      sessionId: SESSION,
      prompt: [{ type: 'text', text: MAIL_TEXT }]
    })
    chat.agent.reply(steer, { outcome: 'injected', queue: 'steering' })
    await eventually(async () => {
      expect(await chat.submissions(draft)).toMatchObject([
        { dispatchState: 'accepted', answeredInTurn: { via: 'steer' } }
      ])
    })
    const [delivery] = await chat.submissions(draft)
    const history = await chat.rig.host.history({ sessionId: HOST_TEST_SESSION, direction: 'tail' })
    expect(history).toMatchObject({
      ok: true,
      page: {
        items: expect.arrayContaining([
          expect.objectContaining({
            itemId: agentJournalSubmissionKey(delivery.clientMessageId),
            body: expect.objectContaining({ blocks: [{ type: 'text', text: MAIL_TEXT }] })
          }),
          expect.objectContaining({
            itemId: delivery.answeredInTurn!.turnItemId,
            body: expect.objectContaining({ kind: 'turn', state: 'running' })
          })
        ])
      }
    })
    await chat.finish()
    expect(chat.methods()).toEqual([PROMPT, EXTENSION])
    expect(await chat.submissions(draft)).toHaveLength(1)
  })

  it.each(['before', 'after'] as const)(
    'prompts once without cancellation when promptRequired arrives %s the active prompt ends',
    async (order) => {
      const chat = await openChat(STEERING)
      const draft = await chat.mail()
      const steer = await chat.request(EXTENSION)
      if (order === 'after') {
        await chat.finish()
      }
      expect(chat.methods()).toEqual([PROMPT, EXTENSION])
      chat.agent.reply(steer, { outcome: 'promptRequired', queue: 'steering' })
      if (order === 'before') {
        await chat.submissions(draft)
        expect(chat.methods()).toEqual([PROMPT, EXTENSION])
        await chat.finish()
      }
      const next = await chat.request(PROMPT, 1)
      expect(next.params).toEqual({
        sessionId: SESSION,
        prompt: [{ type: 'text', text: MAIL_TEXT }]
      })
      chat.agent.reply(next, { stopReason: 'end_turn' })
      await eventually(async () => {
        expect(await chat.submissions(draft)).toMatchObject([{ dispatchState: 'accepted' }])
      })
      expect(chat.methods()).toEqual([PROMPT, EXTENSION, PROMPT])
    }
  )

  it.each(['failed', 'malformed', 'rpc-error'] as const)(
    'waits for the original turn before prompting once on %s',
    async (failure) => {
      const chat = await openChat(STEERING)
      const draft = await chat.mail()
      const steer = await chat.request(EXTENSION)
      if (failure === 'failed') {
        chat.agent.reply(steer, { outcome: 'failed', reason: 'not admitted' })
      } else if (failure === 'malformed') {
        chat.agent.reply(steer, { outcome: 'unexpected' })
      } else {
        chat.agent.fail(steer, -32601, 'Method not found')
      }
      await chat.submissions(draft)
      expect(chat.methods()).toEqual([PROMPT, EXTENSION])
      await chat.finish()
      const next = await chat.request(PROMPT, 1)
      expect(next.params).toEqual({
        sessionId: SESSION,
        prompt: [{ type: 'text', text: MAIL_TEXT }]
      })
      chat.agent.reply(next, { stopReason: 'end_turn' })
      await eventually(async () => {
        expect(await chat.submissions(draft)).toMatchObject([{ dispatchState: 'accepted' }])
      })
      expect(chat.methods()).toEqual([PROMPT, EXTENSION, PROMPT])
    }
  )

  it('refuses to switch permissions while the old child still holds steering mail', async () => {
    const chat = await openChat(STEERING, 'omp', { stopGraceMs: 1 })
    const draft = await chat.mail()
    const steer = await chat.request(EXTENSION)
    await chat.finish()

    expect(
      await chat.adapter.settlePermissionTransition({
        sessionId: HOST_TEST_SESSION,
        fence: 1,
        mode: 'full-access'
      })
    ).toBe(false)

    chat.agent.reply(steer, { outcome: 'promptRequired' })
    const next = await chat.request(PROMPT, 1)
    expect(next.params).toEqual({
      sessionId: SESSION,
      prompt: [{ type: 'text', text: MAIL_TEXT }]
    })
    chat.agent.reply(next, { stopReason: 'end_turn' })
    await eventually(async () => {
      expect(await chat.submissions(draft)).toMatchObject([{ dispatchState: 'accepted' }])
    })
    expect(chat.methods()).toEqual([PROMPT, EXTENSION, PROMPT])
  })

  it('keeps a Steer of waiting mail cancelling the turn when the agent has no steering extension', async () => {
    const chat = await openChat(undefined)
    const draft = await chat.mail()
    expect(await chat.rig.sendNow(draft)).toMatchObject({ ok: true })
    await chat.request(CANCEL)
    await chat.finish('cancelled')
    const next = await chat.request(PROMPT, 1)
    expect(next.params).toEqual({ sessionId: SESSION, prompt: [{ type: 'text', text: MAIL_TEXT }] })
    chat.agent.reply(next, { stopReason: 'end_turn' })
    await eventually(async () => {
      expect(await chat.submissions(draft)).toMatchObject([{ dispatchState: 'accepted' }])
    })
    expect(chat.methods()).toEqual([PROMPT, CANCEL, PROMPT])
    // Cut short only to take the waiting message: a cancellation that reports no stop.
    const [steered, answered] = await chat.endedTurns(2)
    expect(steered).toMatchObject({ outcome: 'cancellation', steered: true })
    expect(answered).toMatchObject({ outcome: 'success' })
    expect(answered).not.toHaveProperty('steered')
  })

  it('keeps a Stop while a message waits a stop', async () => {
    const chat = await openChat(undefined)
    const draft = await chat.mail()
    expect(await chat.rig.sendNow(draft)).toMatchObject({ ok: true })
    await chat.request(CANCEL)
    const stopped = chat.rig.stop()
    // Stop's own cancel: the agent answers the prompt only after it.
    await chat.request(CANCEL, 1)
    chat.agent.reply(chat.first, { stopReason: 'cancelled' })
    expect(await stopped).toMatchObject({ ok: true })
    const [turn] = await chat.endedTurns(1)
    expect(turn).toMatchObject({
      userItemId: agentJournalSubmissionKey(chat.send.id),
      outcome: 'cancellation'
    })
    expect(turn).not.toHaveProperty('steered')
  })

  it('records Stop during retry backoff as cancellation without an error row', async () => {
    const chat = await openChat(STEERING)
    const retry = { sessionId: SESSION, attempt: 1 }
    chat.agent.notify('_omp/retry/start', {
      ...retry,
      maxAttempts: 3,
      delayMs: 1000,
      errorMessage: '502 EOF'
    })
    const stopped = chat.rig.stop()
    await chat.request(CANCEL)
    chat.agent.notify('_omp/retry/end', { ...retry, success: false, finalError: 'Retry cancelled' })
    chat.agent.reply(chat.first, { stopReason: 'cancelled' })
    expect(await stopped).toMatchObject({ ok: true })
    expect((await chat.endedTurns(1))[0]).toMatchObject({ outcome: 'cancellation' })
    const history = await chat.rig.host.history({ sessionId: HOST_TEST_SESSION, direction: 'tail' })
    const statuses =
      history.ok && history.page.items.flatMap(({ body }) => (body.kind === 'status' ? [body] : []))
    expect(statuses).toContainEqual(
      expect.objectContaining({ failure: expect.objectContaining({ kind: 'providerRetrying' }) })
    )
    expect(statuses).not.toContainEqual(expect.objectContaining({ tone: 'error' }))
  })

  it("keeps a steering extension's Stop after an injected Steer a plain stop", async () => {
    const chat = await openChat(STEERING)
    await chat.mail()
    chat.agent.reply(await chat.request(EXTENSION), { outcome: 'injected', queue: 'steering' })
    const stopped = chat.rig.stop()
    await chat.request(CANCEL)
    chat.agent.reply(chat.first, { stopReason: 'cancelled' })
    expect(await stopped).toMatchObject({ ok: true })
    const [turn] = await chat.endedTurns(1)
    expect(turn).toMatchObject({ outcome: 'cancellation' })
    expect(turn).not.toHaveProperty('steered')
  })

  it('admits mail mid-turn only for OMP with initialize support', async () => {
    const supported = await openChat(STEERING)
    await supported.mail()
    supported.agent.reply(await supported.request(EXTENSION), {
      outcome: 'injected',
      queue: 'steering'
    })
    await supported.finish()
    for (const [provider, meta] of [
      ['omp', undefined],
      ['cursor', STEERING]
    ] as const) {
      const chat = await openChat(meta, provider)
      const draft = await chat.mail()
      expect(await chat.submissions(draft)).toEqual([])
      expect(chat.methods()).toEqual([PROMPT])
      await chat.finish()
      chat.agent.reply(await chat.request(PROMPT, 1), { stopReason: 'end_turn' })
      await eventually(async () => {
        expect(await chat.submissions(draft)).toMatchObject([{ dispatchState: 'accepted' }])
      })
      expect(chat.methods()).toEqual([PROMPT, PROMPT])
    }
  })

  it.each([
    {
      label: 'queued-card',
      submit: async (rig: Awaited<ReturnType<typeof openChat>>['rig'], text: string) => {
        const sent = await rig.send(text, 'queue-if-active').result
        if (!sent.ok || !('queued' in sent.value)) {
          throw new Error('expected queued draft')
        }
        expect(await rig.sendNow(sent.value.queued.messageId)).toMatchObject({ ok: true })
        return sent.value.queued.messageId
      }
    },
    {
      label: 'composer-steer',
      submit: async (rig: Awaited<ReturnType<typeof openChat>>['rig'], text: string) => {
        const sent = await rig.send(text).result
        if (!sent.ok || !('queued' in sent.value)) {
          throw new Error('expected queued draft')
        }
        return sent.value.queued.messageId
      }
    }
  ])(
    'recycles an unresponsive child and delivers a $label steer when session/cancel is ignored',
    async ({ submit }) => {
      let notifyCloseStarted!: () => void
      const closeStarted = new Promise<void>((resolve) => {
        notifyCloseStarted = resolve
      })
      let releaseClose!: () => void
      const closeGate = new Promise<void>((resolve) => {
        releaseClose = resolve
      })
      const chat = await openChat(undefined, 'cursor', {
        stopGraceMs: 25,
        onClose: async (child) => {
          notifyCloseStarted()
          await closeGate
          child.exit()
          return true
        }
      })
      for (const update of [
        { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'Done.' } },
        { sessionUpdate: 'usage_update', used: 120, size: 1000 }
      ]) {
        chat.agent.notify('session/update', { sessionId: SESSION, update })
      }
      const followUp = 'Continue with the next step.'
      const draft = await submit(chat.rig, followUp)
      await chat.request(CANCEL)
      await closeStarted
      expect(chat.agentsList).toHaveLength(1)
      expect(await chat.submissions(draft)).toMatchObject([{ dispatchState: 'pending' }])
      releaseClose()
      await vi.waitFor(() => expect(chat.agentsList).toHaveLength(2))
      const second = chat.agentsList[1]!
      await chat.request('session/resume', 0, second)
      const secondPrompt = await chat.request(PROMPT, 0, second)
      expect(secondPrompt.params).toEqual({
        sessionId: SESSION,
        prompt: [{ type: 'text', text: followUp }]
      })
      second.reply(secondPrompt, { stopReason: 'end_turn' })
      await eventually(async () => {
        expect(await chat.submissions(draft)).toMatchObject([
          {
            dispatchState: 'rejected',
            rejection: { kind: 'notDelivered', neverReachedAgent: true }
          },
          { dispatchState: 'accepted' }
        ])
      })
      const history = await chat.rig.host.history({
        sessionId: HOST_TEST_SESSION,
        direction: 'tail'
      })
      expect(history.ok && history.page.items).toContainEqual(
        expect.objectContaining({
          body: expect.objectContaining({
            kind: 'turn',
            userItemId: agentJournalSubmissionKey(chat.send.id),
            state: 'interrupted'
          })
        })
      )
      expect(
        history.ok &&
          history.page.items.some(
            (item) =>
              item.body.kind === 'status' &&
              item.body.tone === 'error' &&
              item.body.failure?.kind === 'providerExited'
          )
      ).toBe(false)
    }
  )

  it('settles held steers as failed instead of wedging when recycle close rejects', async () => {
    let failed = false
    const chat = await openChat(undefined, 'cursor', {
      stopGraceMs: 20,
      onClose: async (child) => {
        if (!failed) {
          failed = true
          throw new Error('kill failed')
        }
        child.exit()
        return true
      }
    })
    const queued = await chat.rig.send('Follow up while close fails.', 'queue-if-active').result
    const draft = queued.ok && 'queued' in queued.value ? queued.value.queued.messageId : ''
    expect(await chat.rig.sendNow(draft)).toMatchObject({ ok: true })
    await chat.request(CANCEL)
    await eventually(async () => {
      expect(await chat.submissions(draft)).toMatchObject([
        { dispatchState: 'rejected', rejection: { kind: 'providerExited' } }
      ])
    })
    expect(chat.agentsList).toHaveLength(1)
  })
})

describe('ACP idle confirmation', () => {
  it.each(['completed', 'failed'] as const)(
    'keeps the agent while a call that outran its turn runs and releases it when %s',
    async (finalStatus) => {
      const chat = await openChat(undefined, 'cursor', { dialect: ANTIGRAVITY_ACP_DIALECT })
      const update = (fields: Record<string, unknown>) =>
        chat.agent.notify('session/update', {
          sessionId: SESSION,
          update: { toolCallId: 'daemon-call', ...fields }
        })
      update({
        sessionUpdate: 'tool_call',
        title: 'node server.js',
        kind: 'execute',
        status: 'in_progress',
        rawInput: { CommandLine: 'node server.js', IsDaemon: true }
      })
      await chat.finish()
      expect(await chat.adapter.confirmIdle(HOST_TEST_SESSION)).toBe('busy')
      update({ sessionUpdate: 'tool_call_update', status: finalStatus })
      await vi.waitFor(() => expect(chat.adapter.confirmIdle(HOST_TEST_SESSION)).toBeUndefined())
    }
  )

  it('does not pin an idle agent for a cancelled call or a closed child', async () => {
    const cancelled = await openChat(undefined, 'cursor', { dialect: ANTIGRAVITY_ACP_DIALECT })
    cancelled.agent.notify('session/update', {
      sessionId: SESSION,
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: 'cancelled-call',
        title: 'sleep 60',
        kind: 'execute',
        status: 'in_progress'
      }
    })
    await cancelled.finish('cancelled')
    expect(cancelled.adapter.confirmIdle(HOST_TEST_SESSION)).toBeUndefined()

    const dead = await openChat(undefined, 'cursor', { dialect: ANTIGRAVITY_ACP_DIALECT })
    dead.agent.notify('session/update', {
      sessionId: SESSION,
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: 'orphaned-call',
        title: 'node server.js',
        kind: 'execute',
        status: 'in_progress'
      }
    })
    await dead.finish()
    expect(await dead.adapter.confirmIdle(HOST_TEST_SESSION)).toBe('busy')
    dead.agent.close()
    await vi.waitFor(() => expect(dead.adapter.confirmIdle(HOST_TEST_SESSION)).toBeUndefined())
  })

  it('keeps an agent while a call runs inside an unprompted wakeup turn', async () => {
    const chat = await openChat(undefined, 'cursor', { dialect: ANTIGRAVITY_ACP_DIALECT })
    await chat.finish()
    expect(chat.adapter.confirmIdle(HOST_TEST_SESSION)).toBeUndefined()
    chat.agent.notify('session/update', {
      sessionId: SESSION,
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: 'wakeup-call',
        title: 'pnpm test',
        kind: 'execute',
        status: 'in_progress'
      }
    })
    await vi.waitFor(async () =>
      expect(await chat.adapter.confirmIdle(HOST_TEST_SESSION)).toBe('busy')
    )
    chat.agent.notify('session/update', {
      sessionId: SESSION,
      update: { sessionUpdate: 'tool_call_update', toolCallId: 'wakeup-call', status: 'completed' }
    })
    await vi.waitFor(() => expect(chat.adapter.confirmIdle(HOST_TEST_SESSION)).toBeUndefined())
  })
})

describe('OMP human steering', () => {
  const OMP_TURN1_USAGE = { inputTokens: 9606, outputTokens: 5, totalTokens: 9611 }
  const OMP_TURN2_USAGE = {
    inputTokens: 157,
    outputTokens: 6,
    totalTokens: 9635,
    cachedReadTokens: 9472
  }
  type Chat = Awaited<ReturnType<typeof openChat>>

  const emitOmpPostAgentEnd = (chat: Chat, replyText: string) => {
    for (const update of [
      { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: replyText } },
      { sessionUpdate: 'usage_update', used: 9606, size: 200_000 },
      { sessionUpdate: 'session_info_update', title: 'Reply' }
    ]) {
      chat.agent.notify('session/update', { sessionId: SESSION, update })
    }
  }

  const queuedId = async (sent: ReturnType<Chat['rig']['send']>, label: string) => {
    const result = await sent.result
    if (!result.ok || !('queued' in result.value)) {
      throw new Error(`Expected ${label}`)
    }
    return result.value.queued.messageId
  }

  const queueAndSendNow = async (chat: Chat, text: string) => {
    const draft = await queuedId(chat.rig.send(text, 'queue-if-active'), 'a waiting Queue card')
    expect(await chat.rig.sendNow(draft)).toMatchObject({ ok: true })
    return draft
  }

  const steerCard = (chat: Chat, text: string) =>
    queuedId(chat.rig.send(text), 'an active-turn Steer card')

  const assistantTexts = async (chat: Chat) => {
    const history = await chat.rig.host.history({ sessionId: HOST_TEST_SESSION, direction: 'tail' })
    return (history.ok ? history.page.items : []).flatMap((item) =>
      item.body.kind === 'message' && item.body.role === 'assistant'
        ? [item.body.blocks.flatMap((b) => (b.type === 'text' ? [b.text] : [])).join('')]
        : []
    )
  }

  const finishSecondPrompt = async (chat: Chat, draft: string, text: string, reply?: string) => {
    const prompt = await chat.request(PROMPT, 1)
    expect(prompt.params).toEqual({ sessionId: SESSION, prompt: [{ type: 'text', text }] })
    if (reply) {
      chat.agent.notify('session/update', {
        sessionId: SESSION,
        update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: reply } }
      })
    }
    chat.agent.reply(prompt, { stopReason: 'end_turn', usage: OMP_TURN2_USAGE })
    await eventually(async () => {
      expect(await chat.submissions(draft)).toMatchObject([{ dispatchState: 'accepted' }])
    })
    expect(await chat.submissions(draft)).toHaveLength(1)
  }

  it.each(['steer', 'send-now'] as const)(
    'joins the running turn on %s and still allows explicit Stop to cancel it',
    async (trigger) => {
      const chat = await openChat(STEERING)
      chat.agent.notify('session/update', {
        sessionId: SESSION,
        update: {
          sessionUpdate: 'tool_call',
          toolCallId: 'bash-1',
          kind: 'execute',
          title: 'sleep 5',
          status: 'in_progress'
        }
      })
      const text = 'Add this without stopping.'
      const draft =
        trigger === 'send-now' ? await queueAndSendNow(chat, text) : await steerCard(chat, text)
      const steer = await chat.request(EXTENSION)
      expect(steer.params).toEqual({ sessionId: SESSION, prompt: [{ type: 'text', text }] })
      chat.agent.reply(steer, { outcome: 'injected', queue: 'steering' })
      await eventually(async () => {
        expect(await chat.submissions(draft)).toMatchObject([
          { dispatchState: 'accepted', answeredInTurn: { via: 'steer' } }
        ])
      })
      expect(chat.methods()).toEqual([PROMPT, EXTENSION])
      const stopped = chat.rig.stop()
      await chat.request(CANCEL)
      await chat.finish('cancelled', OMP_TURN1_USAGE)
      expect(await stopped).toMatchObject({ ok: true })
      expect(chat.methods()).toEqual([PROMPT, EXTENSION, CANCEL])
    }
  )

  it.each(['unsupported', 'failed', 'rpc-error'] as const)(
    'cancels and sends the original Steer once when steering is %s',
    async (outcome) => {
      const supported = outcome !== 'unsupported'
      const chat = await openChat(supported ? STEERING : undefined)
      const text = 'Use the previous Steer behavior if needed.'
      const draft = await steerCard(chat, text)
      if (outcome === 'failed') {
        chat.agent.reply(await chat.request(EXTENSION), { outcome: 'failed' })
      } else if (outcome === 'rpc-error') {
        chat.agent.fail(await chat.request(EXTENSION), -32601, 'Method not found')
      }
      await chat.request(CANCEL)
      await chat.finish('cancelled')
      await finishSecondPrompt(chat, draft, text)
      expect(chat.methods()).toEqual(
        supported ? [PROMPT, EXTENSION, CANCEL, PROMPT] : [PROMPT, CANCEL, PROMPT]
      )
    }
  )

  it('keeps a Steer with an unrecognized reply from being sent twice', async () => {
    const chat = await openChat(STEERING)
    const draft = await steerCard(chat, 'Keep working on this turn.')
    chat.agent.reply(await chat.request(EXTENSION), {})
    await eventually(async () => {
      expect(await chat.submissions(draft)).toMatchObject([{ dispatchState: 'unknown' }])
    })
    await chat.finish()
    expect(chat.methods()).toEqual([PROMPT, EXTENSION])
  })

  it.each(['before', 'after'] as const)(
    'lets an ending OMP turn finish as success when promptRequired arrives %s end_turn so connector replies still post',
    async (order) => {
      const chat = await openChat(STEERING)
      // Match real OMP (#beginCancelCleanup): an early cancel resolves session/prompt as cancelled.
      chat.agent.on(CANCEL, () =>
        chat.agent.reply(chat.first, { stopReason: 'cancelled', usage: OMP_TURN1_USAGE })
      )
      emitOmpPostAgentEnd(chat, 'STEP1_OK')
      const text = 'Follow up right as Turn 1 finishes.'
      const draft = await queueAndSendNow(chat, text)
      const steer = await chat.request(EXTENSION)
      if (order === 'after') {
        await chat.finish('end_turn', OMP_TURN1_USAGE)
      }
      chat.agent.reply(steer, { outcome: 'promptRequired', queue: 'steering' })
      if (order === 'before') {
        await tick()
        expect(chat.methods()).toEqual([PROMPT, EXTENSION])
        await chat.finish('end_turn', OMP_TURN1_USAGE)
      }
      await finishSecondPrompt(chat, draft, text)
      expect(chat.methods()).toEqual([PROMPT, EXTENSION, PROMPT])
      const [t1, t2] = await chat.endedTurns(2)
      expect(t1).toMatchObject({ state: 'completed', outcome: 'success' })
      expect(t1).not.toHaveProperty('steered')
      expect(t2).toMatchObject({ state: 'completed', outcome: 'success' })
      const [reply1] = await assistantTexts(chat)
      expect(reply1).toBe('STEP1_OK')
      const reply = connectorReplyTurnOutcome({
        outcome: t1.outcome!,
        steered: t1.steered,
        prose: reply1!,
        bot: true
      })
      expect(reply).toEqual({ outcome: 'answered', prose: 'STEP1_OK' })
    }
  )

  it('cancels a stuck OMP turn after the promptRequired grace and delivers Send now once on the cancelled ordering', async () => {
    const chat = await openChat(STEERING)
    emitOmpPostAgentEnd(chat, 'OK1_STUCK')
    const text = 'Reply with OK2_AFTER_STUCK_SEND_NOW only.'
    const draft = await queueAndSendNow(chat, text)
    const steer = await chat.request(EXTENSION)
    expect(steer.params).toEqual({ sessionId: SESSION, prompt: [{ type: 'text', text }] })
    chat.agent.reply(steer, { outcome: 'promptRequired', queue: 'steering' })

    // No cancel before the grace expires; once it does, OMP answers session/cancel with cancelled.
    await tick()
    expect(chat.methods()).toEqual([PROMPT, EXTENSION])
    await chat.request(CANCEL, 0, chat.agent, 3_000)
    await chat.finish('cancelled', OMP_TURN1_USAGE)
    await finishSecondPrompt(chat, draft, text, 'OK2')
    expect(chat.methods()).toEqual([PROMPT, EXTENSION, CANCEL, PROMPT])
    const [firstTurn, secondTurn] = await chat.endedTurns(2)
    expect(firstTurn).toMatchObject({
      state: 'interrupted',
      outcome: 'cancellation',
      steered: true
    })
    expect(secondTurn).toMatchObject({ state: 'completed', outcome: 'success' })
    expect(await assistantTexts(chat)).toEqual(['OK1_STUCK', 'OK2'])
  })

  it('holds a Steer behind mail already joining the turn, then joins it too', async () => {
    const chat = await openChat(STEERING)
    await chat.mail()
    const mail = await chat.request(EXTENSION)
    const text = 'Steer after the mail.'
    const draft = await steerCard(chat, text)
    expect(chat.methods()).toEqual([PROMPT, EXTENSION])
    chat.agent.reply(mail, { outcome: 'injected', queue: 'steering' })
    const steer = await chat.request(EXTENSION, 1)
    expect(steer.params).toEqual({ sessionId: SESSION, prompt: [{ type: 'text', text }] })
    chat.agent.reply(steer, { outcome: 'injected', queue: 'steering' })
    await eventually(async () => {
      expect(await chat.submissions(draft)).toMatchObject([
        { dispatchState: 'accepted', answeredInTurn: { via: 'steer' } }
      ])
    })
    await chat.finish()
    expect(chat.methods()).toEqual([PROMPT, EXTENSION, EXTENSION])
  })
})
