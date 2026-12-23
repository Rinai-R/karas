import type { AgentStatusSlice } from '../contracts/agent-status-slice-contract'
import type { AgentStatusRuntime } from '../status-ownership/agent-status-runtime'
import type { AgentLaunchConfigRegistryEntry } from '../contracts/agent-status-contract'
import { copyLaunchConfig } from '../../../../../../shared/agent-launch/startup/agent-launch-config'
import {
  getLaunchConfigForEntry,
  launchConfigRegistryEntriesEqual,
  normalizeLaunchConfigRegistrationMetadata
} from './agent-status-launch-config'

export function createAgentStatusLaunchActions(
  runtime: AgentStatusRuntime
): Pick<
  AgentStatusSlice,
  'registerAgentLaunchConfig' | 'getAgentLaunchConfigForStatusEntry' | 'clearAgentLaunchConfig'
> {
  const { get, set } = runtime
  return {
    registerAgentLaunchConfig: (paneKey, launchConfig, metadata) => {
      set((s) => {
        const copiedLaunchConfig = copyLaunchConfig(launchConfig)
        const nextRegistryEntry: AgentLaunchConfigRegistryEntry = {
          launchConfig: copiedLaunchConfig,
          registeredAt: Date.now(),
          identity: normalizeLaunchConfigRegistrationMetadata(paneKey, metadata)
        }
        const existingRegistryEntry = s.agentLaunchConfigByPaneKey[paneKey]
        const registryChanged = !launchConfigRegistryEntriesEqual(
          existingRegistryEntry,
          nextRegistryEntry
        )
        if (!registryChanged) {
          return s
        }
        return {
          agentLaunchConfigByPaneKey: {
            ...s.agentLaunchConfigByPaneKey,
            [paneKey]: nextRegistryEntry
          }
        }
      })
    },
    getAgentLaunchConfigForStatusEntry: (entry) => getLaunchConfigForEntry(get(), entry),
    clearAgentLaunchConfig: (paneKey) => {
      set((s) => {
        if (!(paneKey in s.agentLaunchConfigByPaneKey)) {
          return s
        }
        const nextLaunchConfigs = { ...s.agentLaunchConfigByPaneKey }
        delete nextLaunchConfigs[paneKey]
        return { agentLaunchConfigByPaneKey: nextLaunchConfigs }
      })
    }
  }
}
