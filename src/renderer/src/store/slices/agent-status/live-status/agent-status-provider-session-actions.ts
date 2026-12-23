import type { AgentStatusSlice } from '../contracts/agent-status-slice-contract'
import type { AgentStatusRuntime } from '../status-ownership/agent-status-runtime'
import type {
  AgentProviderSessionRecordMetadata,
  AgentProviderSessionRouting,
  AgentProviderSessionTiming
} from '../contracts/agent-status-contract'
import type {
  ResumableTuiAgent,
  AgentProviderSessionMetadata
} from '../../../../../../shared/agent-session/lifecycle/agent-session-resume'
import { getAgentResumeArgv } from '../../../../../../shared/agent-launch/startup/agent-resume-argv'
import { resolveAgentPaneAuthorityKey } from '../pane-authority/agent-pane-authority'
import {
  findAgentPaneWorktreeId,
  getTabIdFromPaneKey,
  isRecentlyClosedAgentStatusTab
} from '../pane-authority/agent-status-pane-key-tab-binding'
import { removePaneKeys } from '../pane-authority/agent-status-pane-keyed-records'
import { registryEntryMatchesStatus } from '../launch-config/agent-status-launch-config'
import { settleAttentionRemovedBy } from '../../workspace-attention/attention-removal-follow-up'

export function createAgentStatusProviderSessionActions(
  runtime: AgentStatusRuntime
): Pick<AgentStatusSlice, 'recordAgentProviderSession'> {
  const { get, set, requestFreshness, projectConversation } = runtime
  return {
    recordAgentProviderSession: (
      paneKey: string,
      agent: ResumableTuiAgent,
      providerSession: AgentProviderSessionMetadata,
      timing?: AgentProviderSessionTiming,
      routing?: AgentProviderSessionRouting,
      metadata?: AgentProviderSessionRecordMetadata
    ) => {
      paneKey = resolveAgentPaneAuthorityKey(paneKey)
      const updatedAt = timing?.updatedAt ?? Date.now()
      if (
        paneKey in get().recentlyRetiredAgentStatusPaneKeys ||
        isRecentlyClosedAgentStatusTab(
          get().recentlyClosedAgentStatusTabIds,
          getTabIdFromPaneKey(paneKey)
        ) ||
        !getAgentResumeArgv(agent, providerSession)
      ) {
        return
      }
      let removedLiveStatus = false
      settleAttentionRemovedBy(set, get, () =>
        set((s, changedPaneKeys) => {
          const existingStatus = s.agentStatusByPaneKey.get(paneKey)
          if (existingStatus && updatedAt < existingStatus.updatedAt) {
            return s
          }
          const tabId = routing?.tabId ?? getTabIdFromPaneKey(paneKey) ?? undefined
          const worktreeId =
            routing?.worktreeId ?? existingStatus?.worktreeId ?? findAgentPaneWorktreeId(s, paneKey)
          if (!worktreeId) {
            return s
          }
          const registryEntry = s.agentLaunchConfigByPaneKey[paneKey]
          const registryMatches = registryEntryMatchesStatus({
            entry: registryEntry,
            paneKey,
            agentType: agent,
            tabId,
            terminalHandle: undefined,
            launchToken: metadata?.launchToken,
            providerSession,
            existingProviderSession: existingStatus?.providerSession,
            providerSessionChanged: false
          })
          removedLiveStatus = existingStatus !== undefined
          const nextLive = removedLiveStatus
            ? s.agentStatusByPaneKey.replace([[paneKey, null]])
            : s.agentStatusByPaneKey
          if (removedLiveStatus) {
            changedPaneKeys.add(paneKey)
          }
          const retiredPaneKeys = new Set([paneKey])
          let nextLaunchConfigs = s.agentLaunchConfigByPaneKey
          // An owner's none ends the launch, so its registry entry goes rather than re-stamped.
          if (registryMatches && registryEntry && metadata?.launchConfig !== null) {
            nextLaunchConfigs = {
              ...nextLaunchConfigs,
              [paneKey]: {
                ...registryEntry,
                identity: { ...registryEntry.identity, providerSession }
              }
            }
          } else if (registryEntry) {
            nextLaunchConfigs = { ...nextLaunchConfigs }
            delete nextLaunchConfigs[paneKey]
          }
          const nextConversations = projectConversation(
            s,
            {
              paneKey,
              agentType: agent,
              worktreeId,
              connectionId:
                routing?.connectionId === undefined
                  ? existingStatus?.connectionId
                  : routing.connectionId,
              providerSession
            },
            undefined,
            undefined,
            { identityOnly: true, providerSession }
          )
          return {
            agentStatusByPaneKey: nextLive,
            ...(nextConversations !== s.agentConversationsByPaneKey
              ? { agentConversationsByPaneKey: nextConversations }
              : {}),
            agentLaunchConfigByPaneKey: nextLaunchConfigs,
            acknowledgedAgentsByPaneKey: removePaneKeys(
              s.acknowledgedAgentsByPaneKey,
              retiredPaneKeys
            ),
            // Pane survives, so preserve cutoff/manual-unread against heartbeat history replay; retirement owns cleanup.
            unreadAgentCompletionPanes: removePaneKeys(
              s.unreadAgentCompletionPanes,
              retiredPaneKeys
            ),
            agentStatusEpoch: removedLiveStatus ? s.agentStatusEpoch + 1 : s.agentStatusEpoch,
            sortEpoch: removedLiveStatus ? s.sortEpoch + 1 : s.sortEpoch
          }
        })
      )
      if (removedLiveStatus) {
        requestFreshness(true)
      }
    }
  }
}
