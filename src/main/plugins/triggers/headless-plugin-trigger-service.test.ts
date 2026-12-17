import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  PLUGIN_TRIGGER_LIMIT,
  type PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { PluginTriggerEgressAction } from './plugin-trigger-host'
import {
  HeadlessPluginTriggerService,
  type HeadlessPluginTriggerServiceOptions
} from './headless-plugin-trigger-service'

describe('HeadlessPluginTriggerService', () => {
  const services: HeadlessPluginTriggerService[] = []

  afterEach(() => {
    while (services.length > 0) {
      services.pop()?.close()
    }
  })

  function createService(
    options?: HeadlessPluginTriggerServiceOptions
  ): HeadlessPluginTriggerService {
    const service = new HeadlessPluginTriggerService(options)
    services.push(service)
    return service
  }

  it('manages start/stop/close lifecycle transitions cleanly', () => {
    const service = createService()

    expect(service.isRunning()).toBe(false)

    service.start()
    expect(service.isRunning()).toBe(true)

    // Idempotent start.
    service.start()
    expect(service.isRunning()).toBe(true)

    service.stop()
    expect(service.isRunning()).toBe(false)

    // Idempotent stop and restart.
    service.stop()
    expect(service.isRunning()).toBe(false)

    service.start()
    expect(service.isRunning()).toBe(true)

    service.close()
    expect(service.isRunning()).toBe(false)
    expect(() => service.start()).toThrow('HeadlessPluginTriggerService is closed')
  })

  it('fails closed on ingest and egress while stopped without consuming dedupe keys', async () => {
    const dispatched: PluginTriggerEvent[] = []
    const routerGuard = vi.fn(() => ({ allow: true as const }))
    const egressGuard = vi.fn(() => ({ allow: true as const }))

    const service = createService({
      now: () => 1_700_000_000_000,
      onDispatch: (event) => {
        dispatched.push(event)
      }
    })
    service.registerBeforeRouterDispatch('router-guard', routerGuard)
    service.registerBeforeExternalAction('egress-guard', egressGuard)

    const rawEvent = {
      source: 'github',
      eventType: 'pull_request.opened',
      dedupeKey: 'gh:pr:42',
      convKey: 'topic:reviews',
      trusted: true,
      payload: { prNumber: 42 }
    }
    const egressAction: PluginTriggerEgressAction = {
      kind: 'github.comment',
      target: 'org/repo#42',
      convKey: 'topic:reviews',
      payload: { body: 'LGTM' }
    }

    // Stopped before start(): fails closed.
    const blockedIngest = await service.ingest(rawEvent)
    expect(blockedIngest).toEqual({
      accepted: false,
      blockedBy: 'headless-trigger-service',
      reason: 'Trigger service is not running',
      code: 'service_stopped'
    })

    const blockedEgress = await service.checkEgress(egressAction)
    expect(blockedEgress).toEqual({
      allow: false,
      blockedBy: 'headless-trigger-service',
      reason: 'Trigger service is not running',
      code: 'service_stopped'
    })

    expect(dispatched).toHaveLength(0)
    expect(routerGuard).not.toHaveBeenCalled()
    expect(egressGuard).not.toHaveBeenCalled()

    // Once started, the previously blocked event is accepted cleanly (dedupe key was not burned).
    service.start()

    const acceptedIngest = await service.ingest(rawEvent)
    expect(acceptedIngest).toEqual({
      accepted: true,
      event: { ...rawEvent, receivedAt: 1_700_000_000_000 }
    })
    expect(await service.checkEgress(egressAction)).toEqual({ allow: true })
    expect(dispatched).toHaveLength(1)

    // Stopping again resumes fail-closed behavior.
    service.stop()

    expect(await service.ingest({ ...rawEvent, dedupeKey: 'gh:pr:43' })).toMatchObject({
      accepted: false,
      blockedBy: 'headless-trigger-service',
      code: 'service_stopped'
    })
    expect(await service.checkEgress(egressAction)).toMatchObject({
      allow: false,
      blockedBy: 'headless-trigger-service',
      code: 'service_stopped'
    })
  })

  it('registers trigger sources, enforces source allowlist and limit, and evaluates ingest + egress guards end-to-end', async () => {
    const dispatched: PluginTriggerEvent[] = []
    const service = createService({
      requireRegisteredSources: true,
      now: () => 1_700_000_123_000,
      onDispatch: (event) => {
        dispatched.push(event)
      }
    })

    const unregisterLinear = service.registerTriggerSource({
      id: 'linear-issues',
      source: 'linear',
      description: 'Linear issue triage triggers',
      eventTypes: ['issue.created', 'issue.updated'],
      defaultTrusted: true
    })

    expect(service.listTriggerSources()).toHaveLength(1)
    expect(service.hasTriggerSource('linear', 'issue.created')).toBe(true)
    expect(service.hasTriggerSource('linear', 'issue.deleted')).toBe(false)

    // Duplicate source ID is rejected.
    expect(() =>
      service.registerTriggerSource({
        id: 'linear-issues',
        source: 'linear',
        description: 'Duplicate',
        eventTypes: ['issue.created']
      })
    ).toThrow('Trigger source "linear-issues" is already registered')

    const unsubRouter = service.registerBeforeRouterDispatch('untrusted-block', (event) => {
      if (!event.trusted) {
        return { allow: false, reason: 'Untrusted trigger blocked', code: 'untrusted' }
      }
      return { allow: true }
    })

    const unsubEgress = service.registerBeforeExternalAction('prod-write-guard', (action) => {
      if (action.target.startsWith('prod:')) {
        return { allow: false, reason: 'Production writes require approval', code: 'prod_denied' }
      }
      return { allow: true }
    })

    service.start()

    // Unregistered source is blocked when requireRegisteredSources is enabled.
    const unregistered = await service.ingest({
      source: 'unknown-webhook',
      eventType: 'ping',
      dedupeKey: 'unk:1',
      convKey: 'topic:ops',
      trusted: true,
      payload: {}
    })
    expect(unregistered).toMatchObject({
      accepted: false,
      blockedBy: 'headless-trigger-service',
      code: 'unregistered_source'
    })

    // Registered source blocked by router guard when untrusted.
    const guarded = await service.ingest({
      source: 'linear',
      eventType: 'issue.created',
      dedupeKey: 'lin:1',
      convKey: 'topic:triage',
      trusted: false,
      payload: { key: 'ENG-1' }
    })
    expect(guarded).toEqual({
      accepted: false,
      blockedBy: 'untrusted-block',
      reason: 'Untrusted trigger blocked',
      code: 'untrusted'
    })

    // Registered trusted event is accepted and deduplicated on replay.
    const accepted = await service.ingest({
      source: 'linear',
      eventType: 'issue.created',
      dedupeKey: 'lin:2',
      convKey: 'topic:triage',
      trusted: true,
      payload: { key: 'ENG-2' }
    })
    expect(accepted).toEqual({
      accepted: true,
      event: {
        source: 'linear',
        eventType: 'issue.created',
        dedupeKey: 'lin:2',
        convKey: 'topic:triage',
        trusted: true,
        payload: { key: 'ENG-2' },
        receivedAt: 1_700_000_123_000
      }
    })
    expect(
      await service.ingest({
        source: 'linear',
        eventType: 'issue.created',
        dedupeKey: 'lin:2',
        convKey: 'topic:triage',
        trusted: true,
        payload: { key: 'ENG-2' }
      })
    ).toEqual({
      accepted: false,
      duplicate: true,
      dedupeKey: 'lin:2'
    })
    expect(dispatched).toHaveLength(1)

    // Egress guard allows staging and blocks prod.
    expect(
      await service.checkEgress({
        kind: 'webhook.post',
        target: 'staging:deploy',
        payload: { sha: 'abc123' }
      })
    ).toEqual({ allow: true })

    expect(
      await service.checkEgress({
        kind: 'webhook.post',
        target: 'prod:deploy',
        payload: { sha: 'abc123' }
      })
    ).toEqual({
      allow: false,
      blockedBy: 'prod-write-guard',
      reason: 'Production writes require approval',
      code: 'prod_denied'
    })

    // Unsubscribing hooks and sources restores open/unregistered behavior.
    unsubRouter()
    unsubEgress()
    expect(
      await service.checkEgress({
        kind: 'webhook.post',
        target: 'prod:deploy',
        payload: { sha: 'abc123' }
      })
    ).toEqual({ allow: true })

    unregisterLinear()
    expect(service.listTriggerSources()).toHaveLength(0)

    // Enforce PLUGIN_TRIGGER_LIMIT.
    for (let i = 0; i < PLUGIN_TRIGGER_LIMIT; i += 1) {
      service.registerTriggerSource({
        id: `src-${i}`,
        source: `source-${i}`,
        description: `Source ${i}`,
        eventTypes: ['event.fired']
      })
    }
    expect(() =>
      service.registerTriggerSource({
        id: 'src-overflow',
        source: 'source-overflow',
        description: 'Overflow',
        eventTypes: ['event.fired']
      })
    ).toThrow(`Trigger source limit (${PLUGIN_TRIGGER_LIMIT}) exceeded`)
  })
})
