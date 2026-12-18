import type { useAutomationSetupConsent } from './use-automation-setup-consent'
import type { useAutomationCreateAttempt } from './use-automation-create-attempt'
import type { MobileAutomationRow } from './automation-reply-schema'
import { automationUpdateWrite } from './automation-operations'
import { toAutomationOwnerPrecondition } from '../../../src/shared/automations/ownership/automation-owner-precondition'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import {
  automationUpdateParams,
  type AutomationCreateTarget,
  type AutomationDraft
} from './automation-draft'
const ACTION_OPTIONS = { failWhenDisconnected: true }
export async function saveAutomationDraft({
  client,
  current,
  draft,
  original,
  targets,
  editing,
  setupConsent,
  createAttempt,
  capabilities
}: {
  client: RpcClient
  current: () => boolean
  draft: AutomationDraft
  original: AutomationDraft
  targets: AutomationCreateTarget
  editing?: MobileAutomationRow
  setupConsent: ReturnType<typeof useAutomationSetupConsent>
  createAttempt: ReturnType<typeof useAutomationCreateAttempt>
  capabilities: readonly string[]
}) {
  if ('agent' in targets) {
    await createAttempt.submit(client, draft, targets, capabilities, current)
    return null
  }
  if (editing) {
    const prepared = await setupConsent.prepare(client, draft, targets, current, original)
    if (!prepared || !current()) {
      return null
    }
    const params = automationUpdateParams(editing.automation.id, prepared, original, targets)
    const result = automationUpdateWrite.interpret(
      await automationUpdateWrite.request(
        client,
        {
          ...params,
          expectedOwner: toAutomationOwnerPrecondition(editing.item.selector)
        },
        ACTION_OPTIONS
      )
    )
    return {
      automation: result.automation,
      item: params.destination
        ? { automationId: result.automation.id, selector: params.destination.selector }
        : editing.item
    }
  }
  await createAttempt.submit(client, draft, targets, capabilities, current, () =>
    setupConsent.prepare(client, draft, targets, current)
  )
  return null
}
