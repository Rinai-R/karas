import type { ReactNode } from 'react'
import type { ExecutionHostId } from '../../../src/shared/execution-host/execution-host'
import { botHomeWorktreeId } from '../bots/host-bots-read'
import type { PhoneBot } from '../bots/host-bots-operations'
import { useTransientToast } from '../components/feedback/TransientToast'
import { MobileLoadErrorState, MobileStateView } from '../components/feedback/MobileStateView'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useHostQuery } from '../query/host-query'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { AutomationCatalogNotes, type AutomationHeaderBar } from './AutomationControls'
import { AutomationRunDetails, automationRunBar } from './AutomationRunDetails'
import { automationErrorMessage } from './automation-error'
import { automationRunQuery } from './automation-run-query'
import { useAutomationBots } from './use-automation-bots'
import { useAutomationCatalog } from './use-automation-catalog'

export function AutomationRunScreen(props: {
  client: RpcClient | null
  hostId: string
  hostLabel: string
  executionHost?: ExecutionHostId
  automationId: string
  runId: string
  onBack: () => void
  onOpenBot: (bot: PhoneBot) => void
  header: (bar: AutomationHeaderBar) => ReactNode
}) {
  const t = useMobileTranslation()
  const toast = useTransientToast()
  const { client, hostId, executionHost, automationId, runId } = props
  const catalog = useAutomationCatalog(hostId, client, executionHost)
  const record = useHostQuery(
    automationRunQuery,
    { hostId, client },
    { exec: executionHost ?? 'local' },
    { automationId, runId },
    { enabled: catalog.connected, refetchInterval: executionHost ? 15_000 : false }
  )
  const run = record.data?.run
  const task = catalog.rows.find((row) => row.automation.id === automationId)?.automation
  const bots = useAutomationBots(hostId, executionHost, client, !!task?.bot || !!run?.chatSessionId)
  // A task may have changed bots since the run. Its saved workspace takes precedence.
  const bot = run?.workspaceId
    ? bots.bots?.find((entry) => botHomeWorktreeId(entry) === run.workspaceId)
    : task
      ? bots.forAutomation(task)
      : undefined
  const error = record.error ? automationErrorMessage(record.error, t) : null
  const notes = (
    <AutomationCatalogNotes
      connected={catalog.connected}
      error={catalog.error}
      hostOutdated={catalog.hostOutdated}
      failedLoad={false}
      onRetry={() => void catalog.refresh(true)}
    />
  )
  if (!run) {
    const missing = record.data?.unavailable
    return (
      <>
        {props.header({
          page: { title: t('automations.mobile.runRecord', 'Run details'), onBack: props.onBack }
        })}
        {notes}
        {error ? (
          <MobileLoadErrorState
            error={error}
            onRetry={catalog.connected ? () => void record.refetch() : null}
          />
        ) : missing ? (
          <MobileStateView
            title={t(
              'automations.mobile.runNoLongerRetained',
              'This run is no longer in the host’s history.'
            )}
          />
        ) : (
          <MobileStateView loading title={t('automations.mobile.loadingRuns', 'Loading runs…')} />
        )}
      </>
    )
  }
  return (
    <>
      {props.header(automationRunBar(run, props.onBack, toast.showToast, t))}
      <AutomationRunDetails
        run={run}
        client={client}
        hostId={hostId}
        hostLabel={props.hostLabel}
        executionHost={executionHost}
        connected={catalog.connected}
        onOpenBot={bot ? () => props.onOpenBot(bot) : undefined}
        history={{
          selected: run,
          error,
          unavailable: record.data?.unavailable ?? false,
          scope: record.data?.scope ?? null
        }}
        notes={notes}
        toast={toast.message}
      />
    </>
  )
}
