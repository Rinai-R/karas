import { useAutomationSetupConsent } from './use-automation-setup-consent'
import { OrcaHookTrustDrawer } from '../components/hook-trust/OrcaHookTrustDrawer'
import { useAutomationRuns, type AutomationRunScope } from './use-automation-runs'
import { useMemo, useState, type ReactNode } from 'react'
import type { DeviceStore } from '../device-store/device-store-contract'
import type { PhoneBot } from '../bots/host-bots-operations'
import { useAutomationBots } from './use-automation-bots'
import { useAutomationCreateAttempt } from './use-automation-create-attempt'
import { ScrollView, View } from 'react-native'
import {
  automationEditorDraftPlace,
  discardAutomationEditorDraft
} from './automation-editor-draft-row'
import type { ExecutionHostId } from '../../../src/shared/execution-host/execution-host'

import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { useAutomationPageStack } from './use-automation-page-stack'
import { AutomationPages } from './AutomationPages'
import {
  AutomationCatalogNotes,
  AutomationHeaderButton,
  AutomationTabs,
  type AutomationHeaderBar
} from './AutomationControls'
import { AutomationList, AutomationListBar, useAutomationListSearch } from './AutomationList'
import { AutomationDetail, AutomationRunNowBar, automationDetailBar } from './AutomationDetail'
import { automationTaskActions, scopeOf } from './automation-task-actions'
import { AutomationEditorSheet, type AutomationEditorRequest } from './AutomationEditorSheet'
import { leaveThrough, type AutomationLeaveSlot } from './AutomationEditorNavigation'
import {
  AutomationRecentRuns,
  AutomationRunsBar,
  AutomationRunsView,
  useAutomationRunFilters
} from './AutomationRunList'
import { useTransientToast } from '../components/feedback/TransientToast'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { AutomationRunDetails, automationRunBar } from './AutomationRunDetails'
import type { MobileAutomationRow, MobileAutomationRun } from './automation-reply-schema'

import type { AutomationCreateTarget, AutomationDraft } from './automation-draft'
import { saveAutomationDraft } from './save-automation-draft'
import { useAutomationCatalog, useStartOnAutomation } from './use-automation-catalog'
import { automationStylesSheet as stylesSheet } from './automation-styles'
import { useAutomationProjectNames } from './use-automation-project-names'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useThemedStyles } from '../theme/themed-styles'

export function AutomationManager(props: {
  client: RpcClient | null
  hostId: string
  hostLabel: string
  executionHost?: ExecutionHostId
  draftStore?: DeviceStore
  /** Leaves when a route opened straight on an automation. */
  onExit: () => void
  onOpenBot: (bot: PhoneBot) => void
  onOpenHost?: () => void
  /** Native routes push records, so Back keeps the task page's scroll position. */
  onOpenRun?: (run: MobileAutomationRun, scope: AutomationRunScope) => void
  /** Opens on a new automation's editor, shown once the catalog loads; read on mount only. */
  startInEditor?: boolean
  /** Opens on this automation and its runs once the catalog lists it; read on mount only. */
  startOnAutomation?: string
  /** Each page's bar; the list's carries the Automations / Runs switch as its accessory. */
  renderHeader?: (tabs: ReactNode, bar: AutomationHeaderBar) => ReactNode
  /** Filled while the editor is open, so tab and host switches ask before dropping its edits. */
  leaveGuard?: AutomationLeaveSlot
}) {
  const styles = useThemedStyles(stylesSheet)
  const t = useMobileTranslation()
  const catalog = useAutomationCatalog(props.hostId, props.client, props.executionHost)
  const [tab, setTab] = useState<'automations' | 'runs'>('automations')
  const directDetail = props.startOnAutomation !== undefined
  const stack = useAutomationPageStack(() => setTab('automations'), directDetail)
  const dropDraft = (automationId?: string) =>
    discardAutomationEditorDraft(
      automationEditorDraftPlace(props.hostId, props.draftStore, props.executionHost, automationId)
    )
  const {
    opened,
    openedRun,
    detailVisit,
    openDetail,
    closeDetail,
    openRun,
    openDetailRun,
    closeRun
  } = stack
  // Kept while the sheet slides away, so it leaves with what it showed.
  const [editor, setEditor] = useState<AutomationEditorRequest | null>(
    props.startInEditor ? { key: 0 } : null
  )
  const [editorOpen, setEditorOpen] = useState(props.startInEditor === true)
  // A saved edit closes the sheet onto the automation it saved.
  function closeOn(saved: MobileAutomationRow) {
    setEditorOpen(false)
    openDetail(saved)
  }
  function openEditor(request: Omit<AutomationEditorRequest, 'key'>) {
    // The sheet shows the page's last failure, so an older one shouldn't greet it.
    catalog.setError(null)
    setEditor((current) => ({ ...request, key: (current?.key ?? 0) + 1 }))
    setEditorOpen(true)
  }
  const runFilters = useAutomationRunFilters(catalog.rows)
  const listSearch = useAutomationListSearch(catalog, tab)
  const toast = useTransientToast()
  const insets = useSafeAreaInsets()
  // A link lands on the automation itself, so it shows without the push.
  useStartOnAutomation(catalog, props.startOnAutomation, (row) => openDetail(row, false))
  const createAttempt = useAutomationCreateAttempt(
    catalog.rows,
    editorOpen && editor !== null && !editor.row,
    (saved, initialDraft) => {
      catalog.setError(null)
      openDetail(saved)
      if (initialDraft) {
        openEditor({ row: saved, initialDraft })
      } else {
        setEditorOpen(false)
      }
    },
    catalog.isCurrentSnapshot,
    () => dropDraft()
  )
  const setupConsent = useAutomationSetupConsent(props.client, props.executionHost)
  const projectName = useAutomationProjectNames(
    props.hostId,
    props.client,
    props.executionHost === undefined
  )
  const disabled = !catalog.connected || catalog.busy
  const bots = useAutomationBots(
    props.hostId,
    props.executionHost,
    props.client,
    editorOpen || catalog.rows.some((entry) => entry.automation.bot)
  )
  const targetName = useMemo(
    () => (automation: MobileAutomationRow['automation']) =>
      automation.bot ? bots.forAutomation(automation)?.name : projectName(automation),
    [bots, projectName]
  )
  const row = opened
    ? (catalog.rows.find((entry) => entry.automation.id === opened.automation.id) ?? opened)
    : null
  const rowScope = row ? scopeOf(row) : null
  const history = useAutomationRuns(
    props.client,
    openedRun ? openedRun.scope : row ? rowScope : runFilters.scope,
    catalog.revision,
    catalog.connected,
    openedRun?.run,
    row !== null || openedRun !== null || tab === 'runs'
  )
  function allRuns(automationId = '') {
    runFilters.selectAutomation(automationId)
    setTab('runs')
    closeDetail()
  }
  const { toggle, edit, runNow, remove } = automationTaskActions(
    catalog,
    stack,
    openEditor,
    () => {
      if (directDetail) {
        props.onExit()
      } else {
        setTab('automations')
        closeDetail()
      }
    },
    props.onOpenRun
  )
  function save(
    draft: AutomationDraft,
    original: AutomationDraft,
    targets: AutomationCreateTarget
  ) {
    const editing = editor?.row
    void catalog.perform(
      (client, current) =>
        saveAutomationDraft({
          client,
          current,
          draft,
          original,
          targets,
          editing,
          setupConsent,
          createAttempt,
          capabilities: catalog.capabilities
        }),
      (saved) => {
        if (!saved) {
          return
        }
        const id = saved.automation.id
        dropDraft(id)
        catalog.setRows((rows) => [...rows.filter((row) => row.automation.id !== id), saved])
        closeOn(saved)
      }
    )
  }
  const tabs = (
    <AutomationTabs
      selected={tab}
      onSelect={(next) => leaveThrough(props.leaveGuard, () => setTab(next))}
      disabled={catalog.busy}
    />
  )
  const create = () => {
    createAttempt.reset()
    openEditor({})
  }
  const header = (bar: AutomationHeaderBar) =>
    props.renderHeader ? props.renderHeader(tabs, bar) : bar.page ? null : tabs
  const runsTab = tab === 'runs'
  const loadFailed = !catalog.loaded && catalog.error !== null
  const barHeight = runsTab ? runFilters.barHeight : listSearch.barHeight
  const notes = (failedLoad: boolean) => (
    <AutomationCatalogNotes
      connected={catalog.connected}
      error={catalog.error}
      hostOutdated={catalog.hostOutdated}
      failedLoad={failedLoad}
      onRetry={disabled ? null : () => void catalog.refresh(true)}
    />
  )
  const listPage = (
    <View style={styles.screen}>
      {header({
        trailing: (
          <AutomationHeaderButton
            action="new"
            disabled={disabled || !catalog.loaded}
            onPress={create}
          />
        )
      })}
      <ScrollView
        style={styles.screen}
        contentContainerStyle={[
          styles.grouped,
          // The bar's height counts the bottom inset the screen already pads.
          barHeight !== null && { paddingBottom: Math.max(barHeight - insets.bottom, 0) }
        ]}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
      >
        {notes(loadFailed)}
        {loadFailed ? null : runsTab ? (
          <AutomationRunsView
            query={runFilters.query}
            outcome={runFilters.outcome}
            history={history}
            connected={catalog.connected}
            live={!stack.listCovered}
            onSelect={(run) =>
              props.onOpenRun
                ? props.onOpenRun(run, runFilters.scope)
                : openRun(run, runFilters.scope)
            }
          />
        ) : (
          <AutomationList
            rows={catalog.rows}
            loaded={catalog.loaded}
            search={listSearch}
            disabled={disabled}
            projectName={targetName}
            onCreate={create}
            onOpen={(selected) => openDetail(selected)}
            onToggle={toggle}
          />
        )}
      </ScrollView>
      {runsTab && !loadFailed ? (
        <AutomationRunsBar filters={runFilters} rows={catalog.rows} />
      ) : null}
      <AutomationListBar search={listSearch} covered={stack.listCovered} />
    </View>
  )
  const runPage = openedRun ? (
    <View style={styles.screen}>
      {header(automationRunBar(history.selected ?? openedRun.run, closeRun, toast.showToast, t))}
      <AutomationRunDetails
        run={openedRun.run}
        client={props.client}
        hostId={props.hostId}
        hostLabel={props.hostLabel}
        onOpenBot={botForRun(openedRun.run)}
        executionHost={props.executionHost}
        connected={catalog.connected}
        history={history}
        notes={notes(false)}
        toast={toast.message}
      />
    </View>
  ) : null
  function botForRun(run: MobileAutomationRun) {
    const task = catalog.rows.find((entry) => entry.automation.id === run.automationId)?.automation
    const bot = task && bots.forAutomation(task)
    return bot ? () => props.onOpenBot(bot) : undefined
  }
  const rowBot = row ? bots.forAutomation(row.automation) : undefined
  const detailPage = row ? (
    <View style={styles.screen}>
      {header(
        automationDetailBar(
          row,
          directDetail ? props.onExit : closeDetail,
          {
            disabled,
            onEdit: () => edit(row),
            onRuns: () => allRuns(row.automation.id),
            onDelete: () => remove(row)
          },
          t
        )
      )}
      <ScrollView
        style={styles.screen}
        contentContainerStyle={styles.grouped}
        keyboardShouldPersistTaps="handled"
      >
        {notes(false)}
        <AutomationDetail
          row={row}
          client={props.client}
          disabled={disabled}
          projectName={projectName(row.automation)}
          hostLabel={props.hostLabel}
          bot={rowBot}
          onOpenBot={rowBot ? () => props.onOpenBot(rowBot) : undefined}
          onOpenHost={props.onOpenHost}
          onToggle={(enabled) => toggle(row, enabled)}
          onEdit={(section) => edit(row, section)}
        />
        <AutomationRecentRuns
          history={history}
          connected={catalog.connected}
          live={!stack.detailCovered}
          onSelect={(run) =>
            props.onOpenRun
              ? props.onOpenRun(run, rowScope)
              : openDetailRun(detailVisit(), run, rowScope)
          }
        />
        <AutomationRunNowBar
          disabled={disabled}
          canRun={row.item.selector.kind !== 'orphan'}
          onRun={() => runNow(row)}
          onEdit={() => edit(row)}
        />
      </ScrollView>
    </View>
  ) : null
  return (
    <>
      <AutomationPages stack={stack} list={listPage} detail={detailPage} run={runPage} />
      <AutomationEditorSheet
        request={editor}
        open={editorOpen}
        client={props.client}
        hostId={props.hostId}
        executionHost={props.executionHost}
        draftStore={props.draftStore}
        bots={bots.bots}
        hostLabel={props.hostLabel}
        catalog={catalog}
        leaveGuard={props.leaveGuard}
        onDraftChange={createAttempt.observeDraft}
        onClose={() => setEditorOpen(false)}
        onAfterClose={(key) => setEditor((current) => (current?.key === key ? null : current))}
        onSave={save}
        onBotSaved={(saved) => {
          catalog.setRows((rows) =>
            rows.map((entry) => (entry.automation.id === saved.automation.id ? saved : entry))
          )
          void catalog.refresh()
          closeOn(saved)
        }}
      >
        <OrcaHookTrustDrawer {...setupConsent.drawer} />
      </AutomationEditorSheet>
    </>
  )
}
