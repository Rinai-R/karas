import type { useAutomationCatalog } from './use-automation-catalog'
import type { useAutomationPageStack } from './use-automation-page-stack'
import type { AutomationRunScope } from './use-automation-runs'
import type { AutomationEditorRequest } from './AutomationEditorSheet'
import { toAutomationOwnerPrecondition } from '../../../src/shared/automations/ownership/automation-owner-precondition'
import type { AutomationEditorSection } from './AutomationEditor'
import type { MobileAutomationRow, MobileAutomationRun } from './automation-reply-schema'
import {
  automationDeleteWrite,
  automationRunWrite,
  automationShowRead,
  automationUpdateWrite
} from './automation-operations'
const ACTION_OPTIONS = { failWhenDisconnected: true }
const ownedBy = (row: MobileAutomationRow) => ({
  id: row.automation.id,
  expectedOwner: toAutomationOwnerPrecondition(row.item.selector)
})
export const scopeOf = (row: MobileAutomationRow): AutomationRunScope => ({
  automationId: row.automation.id,
  expectedOwner: toAutomationOwnerPrecondition(row.item.selector)
})
export function automationTaskActions(
  catalog: ReturnType<typeof useAutomationCatalog>,
  stack: ReturnType<typeof useAutomationPageStack>,
  openEditor: (request: Omit<AutomationEditorRequest, 'key'>) => void,
  onRemove: () => void,
  onOpenRun?: (run: MobileAutomationRun, scope: AutomationRunScope) => void
) {
  const { openDetailRun, detailVisit } = stack
  function toggle(selected: MobileAutomationRow, enabled: boolean) {
    void catalog.perform(
      async (client) =>
        automationUpdateWrite.interpret(
          await automationUpdateWrite.request(
            client,
            { ...ownedBy(selected), updates: { enabled } },
            ACTION_OPTIONS
          )
        ),
      ({ automation }) => {
        catalog.setRows((previous) =>
          previous.map((entry) =>
            entry.automation.id === automation.id ? { ...entry, automation } : entry
          )
        )
        stack.setOpened((current) =>
          current?.automation.id === automation.id ? { ...current, automation } : current
        )
      }
    )
  }
  function edit(selected: MobileAutomationRow, section?: AutomationEditorSection) {
    void catalog.perform(
      async (client) =>
        automationShowRead.interpret(
          await automationShowRead.request(client, ownedBy(selected), ACTION_OPTIONS)
        ),
      ({ automation }) =>
        openEditor({
          row: { ...selected, automation },
          ...(automation.bot ? {} : { section })
        })
    )
  }
  async function runNow(selected: MobileAutomationRow): Promise<boolean> {
    let accepted = false
    const visit = detailVisit()
    await catalog.perform(
      async (client) =>
        automationRunWrite.interpret(
          await automationRunWrite.request(client, ownedBy(selected), ACTION_OPTIONS)
        ),
      ({ run }) => {
        accepted = true
        if (onOpenRun) {
          if (visit !== null && detailVisit() === visit) {
            onOpenRun(run, scopeOf(selected))
          }
        } else {
          openDetailRun(visit, run, scopeOf(selected))
        }
      }
    )
    return accepted
  }
  function remove(selected: MobileAutomationRow) {
    void catalog.perform(
      async (client) =>
        automationDeleteWrite.interpret(
          await automationDeleteWrite.request(client, ownedBy(selected), ACTION_OPTIONS)
        ),
      () => {
        catalog.setRows((previous) =>
          previous.filter((entry) => entry.automation.id !== selected.automation.id)
        )
        onRemove()
      }
    )
  }
  return { toggle, edit, runNow, remove }
}
