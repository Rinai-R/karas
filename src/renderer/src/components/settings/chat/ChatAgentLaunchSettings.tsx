import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { isTuiAgentEnabled } from '../../../../../shared/agent-launch/catalog/tui-agent-selection'
import { useEffect, useState } from 'react'
import { ChevronRight, ChevronUp, ExternalLink } from 'lucide-react'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../../shared/execution-host/execution-host'
import { getAgentCatalog, type AgentCatalogEntry } from '@/lib/agent-catalog/agent-catalog'
import { openAppHttpLinkFromAnchor } from '@/lib/browser/navigation/app-http-link-open'
import {
  chatProviderAgents,
  managedRuntimeChatAgents,
  useHostStructuredAgentsVersion
} from '@/runtime/native-chat/agent-catalogs/chat-provider-agents'
import { recomputeOn } from '@/lib/recompute-on'
import {
  readChatProgram,
  resolveChatProgramContext
} from '@/lib/agent-session/launch/inventory/host-chat-program'
import { useChatProgramFacts } from '@/lib/agent-session/launch/inventory/host-chat-program-acquisition'
import { useAppStore } from '@/store/index'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { useAppStoreWithHostStatuses } from '@/store/slices/runtime-status/views/use-runtime-status-view'
import { agentLaunchRouteStoreFor } from '@/lib/agent-session/launch/routing/agent-launch-route-input'
import { readNativeDetectedAgents } from '@/store/slices/agent-inventory/local-detected-agent-store-state'
import { AgentIcon } from '../../agent/icons/AgentIcon'
import {
  AgentOpensAsControl,
  ChatUnavailableOnWindowsNote,
  chatUnavailableOnThisDesktop,
  useAgentChatRuntimeInstall
} from '../../agent/launch-settings/AgentChatChoiceControls'
import {
  buildAgentOpensAs,
  type AgentOpensAs
} from '../../../lib/agent-session/launch/native-chat-provider-choice'
import { ManagedRuntimeInstallRow } from '../../managed-runtime/ManagedRuntimeInstallRow'
import { managedRuntimeInstallPending } from '../../managed-runtime/managed-runtime-install-view'
import { Button } from '../../ui/button'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../search/settings-search'
import { getChatAgentRowEntry, getChatLaunchEntriesByKey } from './chat-launch-search'
import { SettingsIconRow } from '../form-controls/SettingsIconRow'
import { useTranslate } from '@/i18n/use-translate'

const WORKSPACE = { kind: 'floating' } as const

/** One row per installed agent; the rest wait behind a quiet row with their install action. */
export function ChatAgentLaunchSettings({
  settings,
  updateSettings,
  forceVisible = false
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void | Promise<void>
  forceVisible?: boolean
}): React.JSX.Element | null {
  const t = useTranslate()
  const [missingOpen, setMissingOpen] = useState(false)
  const query = useAppStoreKey('settingsSearchQuery')
  const hostAgentsVersion = useHostStructuredAgentsVersion()
  useChatProgramFacts(WORKSPACE)
  useEffect(() => {
    void useAppStore.getState().ensureNativeDetectedAgents()
  }, [])
  const detected = useAppStore(readNativeDetectedAgents)
  const chatOnlyKey = useAppStoreWithHostStatuses((appState, statuses) => {
    const state = agentLaunchRouteStoreFor(appState, statuses)
    const context = resolveChatProgramContext(state, WORKSPACE)
    return chatProviderAgents(LOCAL_EXECUTION_HOST_ID, undefined)
      .filter(
        (agent) =>
          !detected?.includes(agent) &&
          readChatProgram(statuses, agent, context, detected) === 'available'
      )
      .join(' ')
  })
  const chatOnly = new Set(chatOnlyKey.split(' '))
  const managedChatAgents = recomputeOn([hostAgentsVersion], () =>
    managedRuntimeChatAgents(LOCAL_EXECUTION_HOST_ID, undefined)
  )
  const searching = !forceVisible && normalizeSettingsSearchQuery(query) !== ''
  const shown = getAgentCatalog().filter(
    (agent) =>
      isTuiAgentEnabled(agent.id, settings.disabledTuiAgents) &&
      (!searching || matchesSettingsSearch(query, [getChatAgentRowEntry(agent, t)]))
  )
  const isInstalled = (agent: AgentCatalogEntry): boolean =>
    detected?.includes(agent.id) === true || chatOnly.has(agent.id)
  const installed = shown.filter(isInstalled)
  // Until detection answers, nothing is known to be missing.
  const missing = detected === null ? [] : shown.filter((agent) => !isInstalled(agent))
  if (searching && installed.length === 0 && missing.length === 0) {
    return null
  }
  const showsMissing = missingOpen || searching
  const runsManagedChat = (agent: AgentCatalogEntry): boolean =>
    managedChatAgents.has(agent.id) && !chatUnavailableOnThisDesktop(agent.id)
  return (
    <div id={getChatLaunchEntriesByKey(t).agents.targetSectionId} className="scroll-mt-6">
      {installed.map((agent) => {
        const opensAs = recomputeOn([hostAgentsVersion], () =>
          buildAgentOpensAs({
            agent: agent.id,
            cliDetected: detected === null ? null : detected.includes(agent.id),
            chatProgramHere: chatOnly.has(agent.id),
            settings,
            updateSettings
          })
        )
        return opensAs && runsManagedChat(agent) ? (
          <ManagedChatAgentRow key={agent.id} agent={agent} opensAs={opensAs} />
        ) : (
          <ChatAgentRow key={agent.id} agent={agent} opensAs={opensAs} />
        )
      })}
      {detected === null ? (
        <p data-settings-row="" role="status" className="py-3 text-xs text-muted-foreground">
          {t('auto.components.settings.AgentsPane.d83834f5e6', 'Detecting installed agents…')}
        </p>
      ) : null}
      {showsMissing
        ? missing.map((agent) =>
            runsManagedChat(agent) ? (
              <MissingManagedAgentRow key={agent.id} agent={agent} />
            ) : (
              <MissingAgentRow key={agent.id} agent={agent} />
            )
          )
        : null}
      {missing.length > 0 && !searching ? (
        <button
          type="button"
          aria-expanded={missingOpen}
          onClick={() => setMissingOpen(!missingOpen)}
          className="flex min-h-11 w-full items-center gap-3 border-t border-border text-left text-sm text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
        >
          <span className="flex size-5 items-center justify-center">
            {missingOpen ? <ChevronUp className="size-4" /> : <ChevronRight className="size-4" />}
          </span>
          {missingOpen
            ? t('settings.pages.chat.hideUninstalled', 'Hide uninstalled agents')
            : t('settings.pages.chat.showUninstalled', 'Show {{count}} uninstalled agents', {
                count: missing.length
              })}
        </button>
      ) : null}
    </div>
  )
}

function AgentRow({
  agent,
  description,
  line,
  control
}: {
  agent: AgentCatalogEntry
  description?: string
  line?: React.ReactNode
  control: React.ReactNode
}): React.JSX.Element {
  return (
    <SettingsIconRow icon={<AgentIcon agent={agent.id} size={20} />}>
      <SettingsRow label={agent.label} description={description} note={line} control={control} />
    </SettingsIconRow>
  )
}

type ChatAgentRowProps = { agent: AgentCatalogEntry; opensAs: AgentOpensAs | undefined }

function ChatAgentRow({
  agent,
  opensAs,
  line,
  actions
}: ChatAgentRowProps & { line?: React.ReactNode; actions?: React.ReactNode }): React.JSX.Element {
  const t = useTranslate()
  if (!opensAs) {
    return (
      <AgentRow
        agent={agent}
        description={t(
          'settings.pages.chat.cliOnlyReason',
          '{{agent}} has no chat in Karas, so it opens in its CLI.',
          { agent: agent.label }
        )}
        control={
          <span className="text-xs text-muted-foreground">
            {t('settings.agents.defaultOpensAsCli', 'CLI')}
          </span>
        }
      />
    )
  }
  // A saved CLI choice keeps the control, so it can be moved to the chat that does work.
  const chatOnly = opensAs.cliMissing && opensAs.value === 'chat'
  return (
    <AgentRow
      agent={agent}
      description={
        chatOnly
          ? t(
              'settings.agents.installCliForTerminal',
              'Install the {{value0}} CLI to open it in a terminal.',
              { value0: agent.label }
            )
          : undefined
      }
      line={
        chatUnavailableOnThisDesktop(agent.id) ? (
          <ChatUnavailableOnWindowsNote label={agent.label} />
        ) : (
          line
        )
      }
      control={
        <div className="flex flex-wrap items-center justify-end gap-2">
          {actions}
          {chatOnly ? (
            <span className="text-xs text-muted-foreground">
              {t('settings.agents.defaultOpensAsChat', 'Chat')}
            </span>
          ) : (
            <AgentOpensAsControl label={agent.label} opensAs={opensAs} />
          )}
        </div>
      }
    />
  )
}

/** Offers the agent's chat runtime install in its row until this computer has a current copy. */
function ManagedChatAgentRow(props: ChatAgentRowProps): React.JSX.Element {
  const runtime = useAgentChatRuntimeInstall(props.agent.id)
  if (runtime.kind !== 'active' || !managedRuntimeInstallPending(runtime.snapshot)) {
    return <ChatAgentRow {...props} />
  }
  return (
    <ManagedRuntimeInstallRow observation={runtime} agentLabel={props.agent.label} menu={false}>
      {(line, actions) => <ChatAgentRow {...props} line={line} actions={actions} />}
    </ManagedRuntimeInstallRow>
  )
}

function MissingAgentRow({ agent }: { agent: AgentCatalogEntry }): React.JSX.Element {
  const t = useTranslate()
  return (
    <AgentRow
      agent={agent}
      control={
        <Button asChild variant="outline" size="xs">
          <a
            href={agent.homepageUrl}
            target="_blank"
            rel="noopener noreferrer"
            aria-label={t('agentPicker.installAgent', 'Install {{agent}}', { agent: agent.label })}
            onClick={openAppHttpLinkFromAnchor}
          >
            {t('auto.components.settings.AgentsPane.f95b5c79b8', 'Install')}
            <ExternalLink className="size-3" />
          </a>
        </Button>
      }
    />
  )
}

/** Karas downloads this agent's chat program itself, so Install runs here. */
function MissingManagedAgentRow({ agent }: { agent: AgentCatalogEntry }): React.JSX.Element {
  const runtime = useAgentChatRuntimeInstall(agent.id)
  if (runtime.kind !== 'active' || !managedRuntimeInstallPending(runtime.snapshot)) {
    return <MissingAgentRow agent={agent} />
  }
  return (
    <ManagedRuntimeInstallRow observation={runtime} agentLabel={agent.label} menu={false}>
      {(line, actions) => <AgentRow agent={agent} line={line} control={actions} />}
    </ManagedRuntimeInstallRow>
  )
}
