import type { PluginTriggerEvent } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type {
  PluginBeforeRouterDispatchHook,
  PluginBeforeExternalActionHook,
  PluginTriggerIngestResult,
  PluginTriggerEgressAction,
  PluginTriggerEgressResult
} from './plugin-trigger-host'

type RegisteredHook<T> = {
  id: string
  hook: T
}

export function errorMessage(error: unknown): string {
  if (error instanceof Error && error.message.length > 0) {
    return error.message
  }
  return String(error)
}

export class TriggerGuards {
  private readonly beforeRouterDispatchHooks: RegisteredHook<PluginBeforeRouterDispatchHook>[] = []
  private readonly beforeExternalActionHooks: RegisteredHook<PluginBeforeExternalActionHook>[] = []

  registerBeforeRouterDispatch(id: string, hook: PluginBeforeRouterDispatchHook): () => void {
    const entry: RegisteredHook<PluginBeforeRouterDispatchHook> = { id, hook }
    this.beforeRouterDispatchHooks.push(entry)
    return () => {
      const idx = this.beforeRouterDispatchHooks.indexOf(entry)
      if (idx !== -1) {
        this.beforeRouterDispatchHooks.splice(idx, 1)
      }
    }
  }

  registerBeforeExternalAction(id: string, hook: PluginBeforeExternalActionHook): () => void {
    const entry: RegisteredHook<PluginBeforeExternalActionHook> = { id, hook }
    this.beforeExternalActionHooks.push(entry)
    return () => {
      const idx = this.beforeExternalActionHooks.indexOf(entry)
      if (idx !== -1) {
        this.beforeExternalActionHooks.splice(idx, 1)
      }
    }
  }

  protected async guard(
    event: PluginTriggerEvent
  ): Promise<Extract<PluginTriggerIngestResult, { blockedBy: string }> | null> {
    for (const { id, hook } of this.beforeRouterDispatchHooks.slice()) {
      try {
        const decision = await hook(event)
        if (!decision || decision.allow !== true) {
          return {
            accepted: false,
            blockedBy: id,
            reason: decision && 'reason' in decision ? decision.reason : 'Blocked by router guard',
            code: decision && 'code' in decision ? decision.code : undefined
          }
        }
      } catch (error) {
        return {
          accepted: false,
          blockedBy: id,
          reason: errorMessage(error),
          code: 'guard_error'
        }
      }
    }

    return null
  }

  async evaluateEgressAction(
    action: PluginTriggerEgressAction
  ): Promise<PluginTriggerEgressResult> {
    if (action.trusted === false) {
      return {
        allow: false,
        blockedBy: 'trust',
        reason: 'Untrusted events cannot perform external actions'
      }
    }
    for (const { id, hook } of this.beforeExternalActionHooks.slice()) {
      try {
        const decision = await hook(action)
        if (!decision || decision.allow !== true) {
          return {
            allow: false,
            blockedBy: id,
            reason: decision && 'reason' in decision ? decision.reason : 'Blocked by egress guard',
            code: decision && 'code' in decision ? decision.code : undefined
          }
        }
      } catch (error) {
        return {
          allow: false,
          blockedBy: id,
          reason: errorMessage(error),
          code: 'guard_error'
        }
      }
    }

    return { allow: true }
  }
}
