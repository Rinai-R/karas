import { useEffect, useRef, useState } from 'react'
import { translate } from '../i18n/mobile-i18n'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import type { MobileNewTabAgentOption } from '../session/agent-launch/mobile-new-tab-agent-options'
import type { MobileAutomation } from './automation-reply-schema'
import {
  automationSetupKey,
  workspaceMatchesSetup,
  loadAutomationAgents,
  loadAutomationTargets,
  type AutomationTargets
} from './automation-target-inventory'
import { automationDraftEdits, newAutomationDraft, type AutomationDraft } from './automation-draft'
import type { useAutomationEditorDraft } from './use-automation-editor-draft'
import { automationErrorMessage } from './automation-error'
export function useAutomationEditorInventory(
  props: {
    client: RpcClient
    connected: boolean
    current?: MobileAutomation
    initialDraft?: AutomationDraft
  },
  form: ReturnType<typeof useAutomationEditorDraft>,
  botId: string | undefined
) {
  const { draft, setDraft, original } = form
  const initialized = useRef(false)
  const [targets, setTargets] = useState<AutomationTargets | null>(null)
  const [agents, setAgents] = useState<MobileNewTabAgentOption[]>([])
  const [agentsLoading, setAgentsLoading] = useState(true)
  // The agent check's failure, kept untranslated: its line follows the language and its kind is read from it.
  const [agentFailure, setAgentFailure] = useState<{ failure: unknown } | null>(null)
  const [inventoryError, setInventoryError] = useState<string | null>(null)
  const [inventoryLimit, setInventoryLimit] = useState(200)
  const [reload, setReload] = useState(0)
  const [agentReload, setAgentReload] = useState(0)
  const setup = targets?.setups.find((entry) => automationSetupKey(entry) === draft.setupId)
  const workspaces =
    targets?.workspaces.filter((workspace) => setup && workspaceMatchesSetup(workspace, setup)) ??
    []

  useEffect(() => {
    if (!props.connected) {
      return
    }
    let active = true
    const generation = props.client.getGeneration?.()
    void loadAutomationTargets(props.client, inventoryLimit)
      .then((next) => {
        if (!active || generation !== props.client.getGeneration?.()) {
          return
        }
        setTargets(next)
        setInventoryError(null)
        if (!initialized.current) {
          initialized.current = true
          const initial = newAutomationDraft(props.current)
          const target =
            next.setups.find((entry) => automationSetupKey(entry) === initial.setupId) ??
            (props.current
              ? !props.current.runContext &&
                next.setups.filter((entry) => entry.repoId === props.current?.projectId).length ===
                  1
                ? next.setups.find((entry) => entry.repoId === props.current?.projectId)
                : undefined
              : next.setups.find((entry) => !entry.hostId.startsWith('runtime:')))
          initial.setupId = target ? automationSetupKey(target) : initial.setupId
          if (!props.current && target?.kind === 'folder') {
            initial.workspaceMode = 'existing'
          }
          const baseline = original.current
          original.current = initial
          // A bot can be selected and edited before the project inventory arrives.
          const restored = props.initialDraft ?? form.withSavedEdits(initial)
          setDraft((current) => ({ ...restored, ...automationDraftEdits(baseline, current) }))
        }
      })
      .catch((failure: unknown) => {
        if (active && generation === props.client.getGeneration?.()) {
          setInventoryError(automationErrorMessage(failure, translate))
        }
      })
    return () => {
      active = false
    }
  }, [props.client, props.connected, props.current, reload, inventoryLimit])

  useEffect(() => {
    if (botId || !setup || !props.connected) {
      setAgentsLoading(false)
      setAgents([])
      setAgentFailure(null)
      return
    }
    let active = true
    const generation = props.client.getGeneration?.()
    setAgentsLoading(true)
    setAgents([])
    setAgentFailure(null)
    void loadAutomationAgents(
      props.client,
      setup,
      draft.workspaceMode === 'existing' ? draft.workspaceId || undefined : undefined
    )
      .then((options) => {
        if (!active || generation !== props.client.getGeneration?.()) {
          return
        }
        setAgents(options)
        const agentId = options[0]?.agent ?? null
        // The default agent is part of the untouched form, not an edit to ask about.
        original.current.agentId ??= agentId
        setDraft((current) => (current.agentId ? current : { ...current, agentId }))
      })
      .catch((failure: unknown) => {
        if (active && generation === props.client.getGeneration?.()) {
          setAgents([])
          setAgentFailure({ failure })
        }
      })
      .finally(() => {
        if (active && generation === props.client.getGeneration?.()) {
          setAgentsLoading(false)
        }
      })
    return () => {
      active = false
    }
  }, [
    props.client,
    props.connected,
    setup,
    draft.workspaceMode,
    draft.workspaceId,
    agentReload,
    botId
  ])
  return {
    setup,
    workspaces,
    targets,
    agents,
    agentsLoading,
    agentFailure,
    inventoryError,
    setReload,
    setAgentReload,
    loadMore: () =>
      setInventoryLimit(Math.max(inventoryLimit + 200, targets?.coverage.totalCount ?? 0))
  }
}
