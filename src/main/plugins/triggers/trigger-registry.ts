import { randomUUID } from 'node:crypto'
import {
  validateTriggerConfig,
  type TriggerPatch
} from '../../../shared/automations/trigger-management'
import { PLUGIN_TRIGGER_LIMIT } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { HeadlessPluginTriggerService } from './headless-plugin-trigger-service'
import { errorMessage } from './trigger-guards'
import { TriggerInstance, isPush, type TriggerDefinition } from './trigger-instance'
import type { TriggerCheckpoint, TriggerJournal } from './trigger-journal'
import { configureTrigger, initialCheckpoint } from './trigger-scheduler'
import { builtinTriggers, metadata, triggerDefaults } from './trigger-templates'

function recoverLegacyInstance(id: string, state: TriggerCheckpoint): void {
  const separator = id.indexOf('/')
  if (state.instance || separator < 1) {
    return
  }
  const pluginId = id.slice(0, separator)
  const contribution = id.slice(separator + 1)
  const { maxRounds, cron, timezone } = state.config
  state.instance = {
    pluginId,
    templateId: `${pluginId}:${contribution}`,
    description: id,
    mode: maxRounds != null ? 'loop' : cron != null || timezone ? 'schedule' : 'stream'
  }
}

export class TriggerRegistry {
  readonly templates = new Map<string, TriggerDefinition>()
  readonly active = new Map<string, TriggerInstance>()
  readonly unavailable = new Map<string, TriggerCheckpoint>()
  private readonly revokedBeforeRecovery = new Set<string>()
  private readonly journal: TriggerJournal
  readonly ready: Promise<void>
  private awaitingDiscovery = false
  loaded = false

  constructor(
    private readonly service: HeadlessPluginTriggerService,
    private readonly clock: () => number,
    readonly knownBot: (id: string) => boolean
  ) {
    this.journal = service.getHost().journal
    for (const contribution of builtinTriggers) {
      const template = { ...contribution, shadow: !contribution.defaultTrusted }
      const definition = { contribution, template }
      this.templates.set(template.id, definition)
      const state = initialCheckpoint(template, triggerDefaults(template), this.clock())
      this.active.set(
        template.id,
        new TriggerInstance(template.id, definition, state, service, clock)
      )
    }
    this.ready = this.journal.call('checkpoints').then((saved) => {
      for (const [id, state] of saved) {
        const original = this.active.get(id)
        if (original) {
          const { template } = original.definition
          if (template.configFields) {
            state.config.pluginConfig = validateTriggerConfig(
              template,
              state.config.pluginConfig,
              !!state.config.enabled
            )
          }
          original.state = state
          continue
        }
        recoverLegacyInstance(id, state)
        if (state.instance && this.revokedBeforeRecovery.has(state.instance.templateId)) {
          this.disable(id, state)
        } else {
          this.unavailable.set(id, state)
        }
      }
      this.revokedBeforeRecovery.clear()
      // Only oversubscribed profiles need to wait for the full set of plugin templates.
      this.awaitingDiscovery = this.active.size + this.unavailable.size > PLUGIN_TRIGGER_LIMIT
      this.fillVacancies()
      this.loaded = true
      for (const entry of this.active.values()) {
        entry.start()
      }
    })
    void this.ready.catch((error: unknown) => {
      if (service.isRunning()) {
        console.error('[triggers] recovery failed', error)
      }
    })
  }

  async discover(ready?: Promise<void>): Promise<void> {
    await Promise.all([this.ready, ready])
    this.awaitingDiscovery = false
    this.fillVacancies()
    for (const [id, state] of this.unavailable) {
      const templateId = state.instance?.templateId
      if (!templateId) {
        continue
      }
      // Standalone hosts may attach modern subscriptions after the first list request.
      const missing = !this.templates.has(templateId) && (ready || id.includes('/'))
      if (missing && state.config.enabled) {
        this.disable(id, state)
      } else if (!state.deferred) {
        state.deferred = true
        this.persist(id, state, 'save')
      }
    }
  }

  register(definitions: Map<string, TriggerDefinition>): () => void {
    for (const id of definitions.keys()) {
      if (this.templates.has(id)) {
        throw new Error(`Trigger template "${id}" is already registered`)
      }
    }
    for (const [id, definition] of definitions) {
      this.templates.set(id, definition)
    }
    this.fillVacancies()
    return () => {
      for (const [id, definition] of definitions) {
        if (this.templates.get(id) === definition) {
          this.templates.delete(id)
          if (!this.loaded) {
            this.revokedBeforeRecovery.add(id)
          }
        }
      }
      for (const [id, state] of this.unavailable) {
        if (state.config.enabled && state.instance && definitions.has(state.instance.templateId)) {
          this.disable(id, state)
        }
      }
      for (const [id, entry] of this.active) {
        if (definitions.get(entry.definition.template.id) === entry.definition) {
          this.active.delete(id)
          entry.detach()
          this.disable(id, entry.state)
        }
      }
      this.fillVacancies()
    }
  }

  private disable(id: string, state: TriggerCheckpoint): void {
    const disabled = {
      ...state,
      deferred: true,
      config: { ...state.config, enabled: false },
      binding: randomUUID(),
      next: null,
      health: 'disabled'
    }
    this.unavailable.set(id, disabled)
    this.persist(id, disabled, 'cancelAndSave')
  }

  private persist(id: string, state: TriggerCheckpoint, op: 'save' | 'cancelAndSave'): void {
    void this.journal.call(op, id, state).catch((error: unknown) => {
      if (this.service.isRunning()) {
        console.error('[triggers] saving plugin checkpoint failed', error)
      }
    })
  }

  private fillVacancies(): void {
    if (this.awaitingDiscovery || this.active.size >= PLUGIN_TRIGGER_LIMIT) {
      return
    }
    // Old checkpoints have no admission marker. Prefer built-ins and enabled rules on ties.
    const candidates =
      this.active.size + this.unavailable.size <= PLUGIN_TRIGGER_LIMIT
        ? this.unavailable
        : [...this.unavailable].sort(
            ([leftId, left], [rightId, right]) =>
              Number(!!left.deferred) - Number(!!right.deferred) ||
              Number(!!left.instance?.pluginId) - Number(!!right.instance?.pluginId) ||
              Number(!!right.config.enabled) - Number(!!left.config.enabled) ||
              leftId.localeCompare(rightId)
          )
    for (const [id, saved] of candidates) {
      if (this.active.size >= PLUGIN_TRIGGER_LIMIT) {
        break
      }
      const definition = saved.instance && this.templates.get(saved.instance.templateId)
      if (
        !saved.instance ||
        !definition ||
        saved.instance.pluginId !== definition.template.pluginId
      ) {
        continue
      }
      const { template } = definition
      let state = saved
      try {
        if (saved.instance.pluginVersion && saved.instance.mode !== (template.mode ?? 'stream')) {
          const { name, prompt, pluginConfig } = saved.config
          state = initialCheckpoint(
            template,
            { ...triggerDefaults(template), name, prompt, pluginConfig },
            this.clock()
          )
        }
        state = configureTrigger(
          template,
          state,
          {},
          this.clock(),
          !!definition.driver?.pull,
          this.knownBot
        )
        if (isPush(template)) {
          state.next = null
        } else if (state.config.enabled && !template.defaultTrusted && state.next === null) {
          state.next = this.clock()
        }
      } catch (error) {
        state = {
          ...saved,
          config: { ...saved.config, enabled: false },
          next: null,
          health: errorMessage(error)
        }
      }
      state.instance = metadata(template)
      const promoted = saved.deferred
      delete state.deferred
      if (saved.config.enabled && !state.config.enabled) {
        state.binding = randomUUID()
        this.persist(id, state, 'cancelAndSave')
      } else if (promoted) {
        this.persist(id, state, 'save')
      }
      const entry = new TriggerInstance(id, definition, state, this.service, this.clock)
      this.unavailable.delete(id)
      this.active.set(id, entry)
      if (this.loaded) {
        entry.start()
      }
    }
  }

  async create(templateId: string, patch: TriggerPatch): Promise<string> {
    const definition = this.templates.get(templateId)
    if (!definition) {
      throw new Error('Unknown trigger template')
    }
    if (this.active.size >= PLUGIN_TRIGGER_LIMIT) {
      throw new Error(`Trigger source limit (${PLUGIN_TRIGGER_LIMIT}) exceeded`)
    }
    const { template } = definition
    const now = this.clock()
    const base = initialCheckpoint(template, triggerDefaults(template), now)
    const state = configureTrigger(
      template,
      base,
      patch,
      now,
      !!definition.driver?.pull,
      this.knownBot
    )
    state.instance = metadata(template)
    const id = `trigger:${randomUUID()}`
    const entry = new TriggerInstance(id, definition, state, this.service, this.clock)
    this.active.set(id, entry)
    try {
      await this.journal.call('save', id, state)
    } catch (error) {
      entry.detach()
      this.active.delete(id)
      this.fillVacancies()
      throw error
    }
    entry.start()
    return id
  }

  async remove(id: string): Promise<void> {
    const entry = this.active.get(id)
    const state = entry?.state ?? this.unavailable.get(id)
    if (!state) {
      throw new Error('Unknown trigger')
    }
    if (!state.instance || builtinTriggers.some((template) => template.id === id)) {
      throw new Error('Cannot delete a built-in trigger')
    }
    entry?.detach()
    this.active.delete(id)
    this.unavailable.delete(id)
    try {
      await this.journal.call('delete', id)
      if (entry) {
        this.fillVacancies()
      }
    } catch (error) {
      this.unavailable.set(id, state)
      this.fillVacancies()
      throw error
    }
  }
}
