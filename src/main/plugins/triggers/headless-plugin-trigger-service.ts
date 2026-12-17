import {
  PLUGIN_TRIGGER_LIMIT,
  pluginTriggerContributionSchema,
  pluginTriggerEventSchema,
  type PluginTriggerContribution
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import {
  PluginTriggerHost,
  type PluginBeforeExternalActionHook,
  type PluginBeforeRouterDispatchHook,
  type PluginTriggerEgressAction,
  type PluginTriggerEgressResult,
  type PluginTriggerHostOptions,
  type PluginTriggerIngestResult
} from './plugin-trigger-host'

const SERVICE_GUARD_ID = 'headless-trigger-service'

export type HeadlessPluginTriggerServiceOptions = {
  host?: PluginTriggerHost
  requireRegisteredSources?: boolean
} & PluginTriggerHostOptions

export class HeadlessPluginTriggerService {
  private readonly host: PluginTriggerHost
  private readonly ownsHost: boolean
  private readonly requireRegisteredSources: boolean
  private readonly sources = new Map<string, PluginTriggerContribution>()
  private running = false
  private closed = false

  constructor(options: HeadlessPluginTriggerServiceOptions = {}) {
    if (options.host) {
      this.host = options.host
      this.ownsHost = false
    } else {
      this.host = new PluginTriggerHost({
        db: options.db,
        dbPath: options.dbPath,
        onDispatch: options.onDispatch,
        now: options.now
      })
      this.ownsHost = true
    }

    this.requireRegisteredSources = options.requireRegisteredSources ?? false
  }

  start(): void {
    if (this.closed) {
      throw new Error('HeadlessPluginTriggerService is closed')
    }
    this.running = true
  }

  stop(): void {
    this.running = false
  }

  isRunning(): boolean {
    return this.running
  }

  close(): void {
    if (this.closed) {
      return
    }
    this.running = false
    this.closed = true
    if (this.ownsHost) {
      this.host.close()
    }
  }

  getHost(): PluginTriggerHost {
    return this.host
  }

  registerTriggerSource(contribution: PluginTriggerContribution): () => void {
    const parsed = pluginTriggerContributionSchema.parse(contribution)
    if (this.sources.has(parsed.id)) {
      throw new Error(`Trigger source "${parsed.id}" is already registered`)
    }
    if (this.sources.size >= PLUGIN_TRIGGER_LIMIT) {
      throw new Error(`Trigger source limit (${PLUGIN_TRIGGER_LIMIT}) exceeded`)
    }

    this.sources.set(parsed.id, parsed)
    return (): void => {
      if (this.sources.get(parsed.id) === parsed) {
        this.sources.delete(parsed.id)
      }
    }
  }

  listTriggerSources(): PluginTriggerContribution[] {
    return Array.from(this.sources.values())
  }

  hasTriggerSource(source: string, eventType?: string): boolean {
    for (const contribution of this.sources.values()) {
      if (contribution.source !== source) {
        continue
      }
      if (eventType === undefined || contribution.eventTypes.includes(eventType)) {
        return true
      }
    }
    return false
  }

  registerBeforeRouterDispatch(id: string, hook: PluginBeforeRouterDispatchHook): () => void {
    return this.host.registerBeforeRouterDispatch(id, hook)
  }

  registerBeforeExternalAction(id: string, hook: PluginBeforeExternalActionHook): () => void {
    return this.host.registerBeforeExternalAction(id, hook)
  }

  async ingest(event: unknown): Promise<PluginTriggerIngestResult> {
    if (!this.running) {
      return {
        accepted: false,
        blockedBy: SERVICE_GUARD_ID,
        reason: 'Trigger service is not running',
        code: 'service_stopped'
      }
    }

    if (this.requireRegisteredSources) {
      const parsed = pluginTriggerEventSchema.safeParse(event)
      if (!parsed.success) {
        return this.host.ingestEvent(event)
      }
      if (!this.hasTriggerSource(parsed.data.source, parsed.data.eventType)) {
        return {
          accepted: false,
          blockedBy: SERVICE_GUARD_ID,
          reason: `Trigger source "${parsed.data.source}" (${parsed.data.eventType}) is not registered`,
          code: 'unregistered_source'
        }
      }
    }

    return this.host.ingestEvent(event)
  }

  async checkEgress(action: PluginTriggerEgressAction): Promise<PluginTriggerEgressResult> {
    if (!this.running) {
      return {
        allow: false,
        blockedBy: SERVICE_GUARD_ID,
        reason: 'Trigger service is not running',
        code: 'service_stopped'
      }
    }

    return this.host.evaluateEgressAction(action)
  }
}
