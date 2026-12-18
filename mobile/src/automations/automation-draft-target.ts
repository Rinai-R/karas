import { assertAutomationExtraAgentArgs } from '../../../src/shared/automations/launch/automation-extra-agent-args-record'
import { isTuiAgent } from '../../../src/shared/agent-launch/catalog/tui-agent-config'
import type { RpcSendParams } from '../../../src/shared/rpc-contract/rpc-send-params'
import type { AutomationTargets } from './automation-target-inventory'
import { AutomationDraftValidationError } from './automation-error'
import {
  automationTargetContext,
  automationTargetDestination,
  automationSetupKey,
  workspaceMatchesSetup
} from './automation-target-inventory'
import type { AutomationDraft } from './automation-draft'
// The host checks arguments for an agent or surface this build doesn't know.
export function assertKnownExtraAgentArgs(draft: AutomationDraft): void {
  const { agentId, surface } = draft
  if (
    isTuiAgent(agentId) &&
    (surface === undefined || surface === 'chat' || surface === 'terminal')
  ) {
    assertAutomationExtraAgentArgs({ ...draft, agentId, surface })
  }
}
type AutomationTarget = Pick<
  RpcSendParams<'automation.create'>,
  'repo' | 'workspaceMode' | 'workspace' | 'runContext' | 'destination'
>

// Retargeting a saved automation keeps its agent, which may be one this build doesn't know.
export function automationTarget(
  draft: AutomationDraft,
  targets: AutomationTargets
): AutomationTarget {
  const setup = targets.setups.find((entry) => automationSetupKey(entry) === draft.setupId)
  if (!setup || !draft.agentId) {
    throw new AutomationDraftValidationError('project')
  }
  assertKnownExtraAgentArgs(draft)
  const workspace = targets.workspaces.find(
    (entry) => entry.worktreeId === draft.workspaceId && workspaceMatchesSetup(entry, setup)
  )
  if (draft.workspaceMode === 'existing' && !workspace) {
    throw new AutomationDraftValidationError('workspace')
  }
  if (setup.kind === 'folder' && draft.workspaceMode !== 'existing') {
    throw new AutomationDraftValidationError('workspace')
  }
  return {
    repo: `id:${setup.repoId}`,
    workspaceMode: draft.workspaceMode,
    ...(draft.workspaceMode === 'existing' && workspace
      ? { workspace: `id:${workspace.worktreeId}` }
      : {}),
    runContext: automationTargetContext(setup),
    destination: automationTargetDestination(
      setup,
      draft.workspaceMode === 'existing' ? workspace : undefined,
      targets
    )
  }
}
