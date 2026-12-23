import { useRef } from 'react'
import { toast } from 'sonner'
import type { TuiAgent } from '../../../../../../shared/agent-launch/catalog/tui-agent'
import { wholeAgentEnvironmentUpdates } from '../../../../../../shared/agent-launch/choices/agent-launch-permission-updates'
import {
  agentLaunchSettingsMutationUpdates,
  type AgentLaunchSettingsMutation
} from '../../../../../../shared/agent-launch/choices/agent-launch-settings'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import { useTranslate } from '@/i18n/use-translate'
import { getAgentLabel } from '@/lib/agent-catalog/agent-catalog'
import { callRuntimeRpc } from '@/runtime/rpc/calls/runtime-rpc-call'
import { useAppStore } from '@/store/index'
import {
  useAgentPermissionOverrideNotice,
  type SelectPermissionOverrides
} from '../permissions/agent-permission-override-notice'

const LOCAL_TARGET = { kind: 'local' } as const

/** Resets each selected agent to the shared default, rereading the selection before every write. */
async function resetPermissionOverrides(
  readSelected: () => Promise<ReturnType<SelectPermissionOverrides>>,
  failed: (agent: TuiAgent | undefined) => (error: unknown) => void
): Promise<void> {
  let agent: TuiAgent | undefined
  let attempted = false
  try {
    for (agent of await readSelected()) {
      if ((await readSelected()).includes(agent)) {
        attempted = true
        await callRuntimeRpc(LOCAL_TARGET, 'settings.mutateAgentLaunch', {
          type: 'permission',
          agent,
          choice: 'default'
        })
      }
    }
  } catch (error) {
    failed(agent)(error)
  } finally {
    if (attempted) {
      await useAppStore.getState().fetchSettings({ deferOwnerWorktreeVisibilityDefaults: true })
    }
  }
}

/** Serialized writes of this computer's agent launch settings, with the kept-override notice. */
export function useLocalAgentLaunchMutations(settings: GlobalSettings): {
  mutate: (mutation: AgentLaunchSettingsMutation) => Promise<void>
  saveEnvironment: (agent: TuiAgent, requested: Record<string, string>) => Promise<void>
} {
  const t = useTranslate()
  const notify = useAgentPermissionOverrideNotice()
  const tail = useRef<Promise<void> | null>(null)
  const enqueue = (operation: () => Promise<void>): Promise<void> => {
    const write = (tail.current ?? Promise.resolve()).catch(() => {}).then(operation)
    tail.current = write
    return write
  }
  const current = () => useAppStore.getState().settings ?? settings
  const permissions = (latest = current()) => {
    return latest.agentPermissionDefault
      ? { default: latest.agentPermissionDefault, overrides: latest.agentPermissionOverrides ?? {} }
      : undefined
  }
  const failed = (agent: TuiAgent | undefined) => (error: unknown) => {
    toast.error(
      agent
        ? t(
            'settings.agents.localSaveFailedAgent',
            '{{agent}} settings could not be saved. Try again.',
            { agent: getAgentLabel(agent) }
          )
        : t('settings.agents.localSaveFailed', 'Agent settings could not be saved. Try again.')
    )
    throw error
  }
  const write = (
    agent: TuiAgent | undefined,
    compute: (current: GlobalSettings, platform: NodeJS.Platform) => Partial<GlobalSettings>
  ): Promise<GlobalSettings> => {
    return Promise.resolve()
      .then(async () => {
        const latest = current()
        const updates = compute(latest, window.api.platform.get().platform)
        let acknowledged = latest
        if (Object.keys(updates).length) {
          await useAppStore.getState().updateSettingsOrThrow(updates, (settings) => {
            acknowledged = settings
          })
        }
        return acknowledged
      })
      .catch(failed(agent))
  }
  const apply = (agent: TuiAgent | undefined, compute: Parameters<typeof write>[1]) =>
    enqueue(async () => {
      await write(agent, compute)
    })
  const follow = (select: SelectPermissionOverrides) =>
    enqueue(() =>
      resetPermissionOverrides(
        async () => select(permissions(await window.api.settings.get())),
        failed
      )
    )
  const mutate = (mutation: AgentLaunchSettingsMutation): Promise<void> =>
    enqueue(async () => {
      const before = permissions()
      if (mutation.type === 'launch-choices') {
        try {
          await callRuntimeRpc(LOCAL_TARGET, 'settings.mutateAgentLaunch', mutation)
          await useAppStore.getState().fetchSettings({ deferOwnerWorktreeVisibilityDefaults: true })
        } catch (error) {
          failed(mutation.agent)(error)
        }
        return
      }
      const after = await write(
        mutation.type !== 'default' && 'agent' in mutation ? mutation.agent : undefined,
        (latest, platform) => agentLaunchSettingsMutationUpdates(latest, mutation, platform)
      )
      notify(before, permissions(after), mutation, follow)
    })
  const saveEnvironment = (agent: TuiAgent, requested: Record<string, string>): Promise<void> =>
    apply(agent, (current, platform) =>
      wholeAgentEnvironmentUpdates(current, agent, requested, platform)
    )
  return { mutate, saveEnvironment }
}
