import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  PLUGIN_TRIGGER_LIMIT,
  pluginTriggerContributionSchema,
  type PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import { PluginTriggerHost, type PluginTriggerEgressAction } from './plugin-trigger-host'

describe('PluginTriggerHost', () => {
  const hosts: PluginTriggerHost[] = []

  afterEach(() => {
    while (hosts.length > 0) {
      hosts.pop()?.close()
    }
  })

  function createHost(
    options?: ConstructorParameters<typeof PluginTriggerHost>[0]
  ): PluginTriggerHost {
    const host = new PluginTriggerHost(options)
    hosts.push(host)
    return host
  }

  it('validates trigger contribution schema and enforces limit constant', () => {
    expect(PLUGIN_TRIGGER_LIMIT).toBe(32)
    const parsed = pluginTriggerContributionSchema.parse({
      id: 'github-webhook',
      source: 'github',
      description: 'Ingests GitHub PR and issue events',
      eventTypes: ['pull_request.opened', 'issues.opened'],
      defaultTrusted: false
    })
    expect(parsed.source).toBe('github')
    expect(parsed.defaultTrusted).toBe(false)
  })

  it('atomically deduplicates events with the same dedupeKey', async () => {
    const dispatched: PluginTriggerEvent[] = []
    const host = createHost({
      now: () => 1_700_000_000_000,
      onDispatch: (event) => {
        dispatched.push(event)
      }
    })

    const rawEvent = {
      source: 'linear',
      eventType: 'issue.created',
      dedupeKey: 'linear:issue:123',
      convKey: 'topic:eng-triage',
      trusted: true,
      payload: { issueId: 'ENG-123' }
    }

    const first = await host.ingestEvent(rawEvent)
    const replay = await host.ingestEvent(rawEvent)

    expect(first).toEqual({
      accepted: true,
      event: { ...rawEvent, receivedAt: 1_700_000_000_000 }
    })
    expect(replay).toEqual({
      accepted: false,
      duplicate: true,
      dedupeKey: 'linear:issue:123'
    })
    expect(dispatched).toHaveLength(1)
  })

  it('suppresses events via beforeRouterDispatch during quiet hours and supports unsubscribe', async () => {
    const onDispatch = vi.fn()
    const host = createHost({ onDispatch })

    const unsubscribe = host.registerBeforeRouterDispatch('quiet-hours', (event) => {
      if (!event.trusted) {
        return { allow: false, reason: 'Suppressed during quiet hours', code: 'quiet_hours' }
      }
      return { allow: true }
    })

    const blocked = await host.ingestEvent({
      source: 'webhook',
      eventType: 'alert.fired',
      dedupeKey: 'alert:1',
      convKey: 'topic:ops',
      trusted: false,
      payload: { severity: 'low' },
      receivedAt: 1_700_000_001_000
    })

    expect(blocked).toEqual({
      accepted: false,
      blockedBy: 'quiet-hours',
      reason: 'Suppressed during quiet hours',
      code: 'quiet_hours'
    })
    expect(onDispatch).not.toHaveBeenCalled()

    unsubscribe()

    const allowed = await host.ingestEvent({
      source: 'webhook',
      eventType: 'alert.fired',
      dedupeKey: 'alert:2',
      convKey: 'topic:ops',
      trusted: false,
      payload: { severity: 'low' },
      receivedAt: 1_700_000_002_000
    })

    expect(allowed.accepted).toBe(true)
    expect(onDispatch).toHaveBeenCalledTimes(1)
  })

  it('fails closed when a beforeRouterDispatch hook throws', async () => {
    const onDispatch = vi.fn()
    const host = createHost({ onDispatch })

    host.registerBeforeRouterDispatch('broken-guard', () => {
      throw new Error('guard crashed')
    })

    const result = await host.ingestEvent({
      source: 'github',
      eventType: 'push',
      dedupeKey: 'gh:push:1',
      convKey: 'topic:ci',
      trusted: true,
      payload: { ref: 'refs/heads/main' }
    })

    expect(result).toEqual({
      accepted: false,
      blockedBy: 'broken-guard',
      reason: 'guard crashed',
      code: 'guard_error'
    })
    expect(onDispatch).not.toHaveBeenCalled()
  })

  it('evaluates beforeExternalAction hooks in order and fails closed on refusal or throw', async () => {
    const host = createHost()
    const action: PluginTriggerEgressAction = {
      kind: 'http.post',
      target: 'https://api.example.com/comment',
      convKey: 'topic:triage',
      payload: { body: 'hello' }
    }

    expect(await host.evaluateEgressAction(action)).toEqual({ allow: true })

    const unsubRefuse = host.registerBeforeExternalAction('policy-guard', () => ({
      allow: false,
      reason: 'External writes disabled',
      code: 'egress_denied'
    }))

    expect(await host.evaluateEgressAction(action)).toEqual({
      allow: false,
      blockedBy: 'policy-guard',
      reason: 'External writes disabled',
      code: 'egress_denied'
    })

    unsubRefuse()

    host.registerBeforeExternalAction('throwing-guard', () => {
      throw new Error('policy store unavailable')
    })

    expect(await host.evaluateEgressAction(action)).toEqual({
      allow: false,
      blockedBy: 'throwing-guard',
      reason: 'policy store unavailable',
      code: 'guard_error'
    })
  })

  it('passes valid trusted and untrusted events cleanly and rejects invalid payloads', async () => {
    const dispatched: PluginTriggerEvent[] = []
    const host = createHost({
      onDispatch: (event) => {
        dispatched.push(event)
      }
    })

    const trustedResult = await host.ingestEvent({
      source: 'slack',
      eventType: 'message.posted',
      dedupeKey: 'slack:1',
      convKey: 'topic:general',
      trusted: true,
      payload: { text: 'hi' },
      receivedAt: 100
    })

    const untrustedResult = await host.ingestEvent({
      source: 'email',
      eventType: 'mail.received',
      dedupeKey: 'mail:1',
      convKey: 'topic:support',
      trusted: false,
      payload: { subject: 'help' },
      receivedAt: 200
    })

    const invalidResult = await host.ingestEvent({
      source: '',
      eventType: 'mail.received',
      dedupeKey: 'mail:2',
      convKey: 'topic:support',
      trusted: false,
      payload: {}
    })

    expect(trustedResult.accepted).toBe(true)
    expect(untrustedResult.accepted).toBe(true)
    expect(invalidResult).toMatchObject({ accepted: false, invalid: true })
    expect(dispatched).toHaveLength(2)
    expect(dispatched[0]?.trusted).toBe(true)
    expect(dispatched[1]?.trusted).toBe(false)
  })
})
