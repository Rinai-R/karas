import { CalendarClock } from 'lucide-react-native'
import { useCallback, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Alert, Animated as ScrollAnimated, View } from 'react-native'
import { AutomationHeaderButton } from '../../automations/AutomationControls'
import { AutomationRecentRuns } from '../../automations/AutomationRunList'
import {
  useOpenMobileAutomations,
  type OpenMobileAutomations
} from '../../automations/use-open-mobile-automations'
import { useAutomationBots } from '../../automations/use-automation-bots'
import { toAutomationOwnerPrecondition } from '../../../../src/shared/automations/ownership/automation-owner-precondition'
import {
  automationErrorMessage,
  automationOutcomeUnknownMessage
} from '../../automations/automation-error'
import { automationUpdateWrite } from '../../automations/automation-operations'
import type { MobileAutomationRow } from '../../automations/automation-reply-schema'
import { useAutomationCatalog } from '../../automations/use-automation-catalog'
import { useAutomationRuns } from '../../automations/use-automation-runs'
import { useAutomationProjectNames } from '../../automations/use-automation-project-names'
import {
  AutomationGroups,
  automationsEmptyMessage,
  automationsEmptyTitle
} from '../../automations/AutomationList'
import { describeLoadError } from '../../components/feedback/load-error-description'
import { MobileStateView } from '../../components/feedback/MobileStateView'
import { AutoHeight } from '../../components/motion/AutoHeight'
import { hostPickerOptions } from '../../host-catalog/selection/use-connected-host-picker'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useResponsiveLayout } from '../../layout/responsive-layout'
import { spacing } from '../../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import { useHostClient } from '../../transport/connection/host-client-hooks'
import type { ConnectionState } from '../../transport/connection/connection-state'
import type { HostCatalogEntry, HostProfile } from '../../host-catalog/host-profile'
import { useHostDisplay } from '../../host-descriptors/use-host-display'
import { MobileHomeAutomationRow } from './MobileHomeAutomationRows'
import { useHomeTabComputer } from './MobileHomeTabComputer'
import { useHomeTabHost } from './home-tab-host'
import { MobileHomeTabHeader, useMobileHomeTabTitle } from './MobileHomeTabHeader'
import { HostUpdateNotice } from '../../host-update-notice/HostUpdateNotice'

const UPDATE_OPTIONS = { failWhenDisconnected: true }
type AutomationCatalog = ReturnType<typeof useAutomationCatalog>

/** One desktop's automations and recent runs; managing them happens on the Automations page. */
export function MobileHomeAutomationsTab(props: {
  active?: boolean
  hosts: readonly HostProfile[]
  connectedHosts: readonly HostProfile[]
  hostCatalog: readonly HostCatalogEntry[]
  hostCatalogLoaded: boolean
  hostCatalogAuthoritative: boolean
  hostStates: Record<string, ConnectionState>
  bottomInset: number
}) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(stylesSheet)
  const { isWideLayout, contentMaxWidth } = useResponsiveLayout()
  const { host, loading, pick } = useHomeTabHost('automations', {
    hosts: props.hosts,
    preferred: props.connectedHosts,
    catalog: props.hostCatalog,
    catalogLoaded: props.hostCatalogLoaded,
    catalogAuthoritative: props.hostCatalogAuthoritative
  })
  const hostId = host?.id ?? null
  const openAutomations = useOpenMobileAutomations()
  const tabTitle = useMobileHomeTabTitle()
  const title = t('home.tabs.automations', 'Automations')
  const hostTitle = useHostDisplay(host).title
  const computerOptions = useMemo(() => hostPickerOptions(t, [...props.hosts]), [props.hosts, t])
  const { computer, picker } = useHomeTabComputer({
    label: hostTitle,
    state: host ? (props.hostStates[host.id] ?? 'disconnected') : null,
    pickerTitle: t('home.automationsTab.showFor', 'Show automations for'),
    options: computerOptions,
    selected: hostId ?? '',
    onPick: pick,
    chooseLabel: t('home.tabs.chooseComputer', '{{desktop}}, choose another computer', {
      desktop: hostTitle
    })
  })
  return (
    <>
      <MobileHomeTabHeader
        large
        title={title}
        tabTitle={tabTitle}
        computer={host ? computer : null}
        trailing={
          hostId ? (
            <AutomationHeaderButton
              action="new"
              disabled={props.hostStates[hostId] !== 'connected'}
              onPress={() => openAutomations(hostId, { create: true })}
            />
          ) : undefined
        }
      />
      <ScrollAnimated.ScrollView
        {...tabTitle.scrollProps}
        contentContainerStyle={[
          { flexGrow: 1, paddingBottom: props.bottomInset },
          isWideLayout && { maxWidth: contentMaxWidth, width: '100%', alignSelf: 'center' }
        ]}
        showsVerticalScrollIndicator={false}
      >
        <View style={styles.content}>
          {loading ? (
            <MobileStateView
              loading
              title={t('home.automationsTab.loading', 'Loading automations…')}
            />
          ) : host ? (
            <HostAutomations
              key={host.id}
              active={props.active !== false}
              host={host}
              state={props.hostStates[host.id]}
              onOpen={openAutomations}
            />
          ) : (
            <AutomationsEmpty
              title={t('home.automationsTab.emptyTitle', 'Schedule agent work')}
              message={t(
                'home.automationsTab.pairComputer',
                'Pair a computer to view and run automations.'
              )}
            />
          )}
        </View>
      </ScrollAnimated.ScrollView>
      {picker}
    </>
  )
}

function HostAutomations(props: {
  active: boolean
  host: HostProfile
  state: ConnectionState | undefined
  onOpen: OpenMobileAutomations
}) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(stylesSheet)
  const desktop = useHostDisplay(props.host).title
  const { client } = useHostClient(props.host.id, { passive: true })
  const catalog = useAutomationCatalog(props.host.id, client)
  const history = useAutomationRuns(
    client,
    null,
    catalog.revision,
    catalog.connected && props.active
  )
  const enabled = useOptimisticEnabled(catalog)
  const { onOpen, host } = props
  const openRow = useCallback(
    (row: MobileAutomationRow) => onOpen(host.id, { automation: row.automation.id }),
    [host.id, onOpen]
  )
  const bots = useAutomationBots(
    host.id,
    undefined,
    client,
    props.active && catalog.rows.some((row) => row.automation.bot)
  )
  const projectName = useAutomationProjectNames(
    host.id,
    client,
    true,
    props.active && catalog.rows.some((row) => !row.automation.bot)
  )
  const emptyTitle = t('home.automationsTab.emptyTitle', 'Schedule agent work')

  if (!catalog.loaded) {
    if (catalog.error) {
      // The catalog reports an old desktop's missing automation methods with this sentence.
      const outdated = catalog.hostOutdated
      return outdated ? (
        <HostUpdateNotice
          hostId={props.host.id}
          hostName={desktop}
          variant="screen"
          feature={t('home.automationsTab.needsNewerOrca', 'Automations need a newer version.')}
        />
      ) : (
        <AutomationsEmpty
          title={emptyTitle}
          message={describeLoadError(catalog.error, t).message}
        />
      )
    }
    if (props.state !== 'connected') {
      return (
        <AutomationsEmpty
          title={emptyTitle}
          message={t(
            'home.automationsTab.connectDesktop',
            'Connect {{desktop}} to view and run automations.',
            { desktop }
          )}
        />
      )
    }
    return (
      <MobileStateView loading title={t('home.automationsTab.loading', 'Loading automations…')} />
    )
  }
  if (catalog.rows.length === 0) {
    return (
      <AutomationsEmpty title={automationsEmptyTitle(t)} message={automationsEmptyMessage(t)} />
    )
  }
  return (
    <>
      <View style={styles.schedule}>
        <AutoHeight>
          <View style={styles.groups}>
            <AutomationGroups
              rows={catalog.rows}
              enabled={enabled.valueOf}
              renderRow={(row) => (
                <MobileHomeAutomationRow
                  key={row.automation.id}
                  row={row}
                  target={
                    row.automation.bot
                      ? bots.forAutomation(row.automation)?.name
                      : projectName(row.automation)
                  }
                  enabled={enabled.valueOf(row)}
                  disabled={!catalog.connected || catalog.busy}
                  onToggle={enabled.toggle}
                  onOpen={openRow}
                />
              )}
            />
          </View>
        </AutoHeight>
      </View>
      <AutomationRecentRuns
        home
        history={history}
        connected={catalog.connected}
        live={props.active}
        onSelect={(run) => onOpen(host.id, { run })}
      />
    </>
  )
}

// The switch shows the requested value until the host answers; a refused write falls back to the host's.
function useOptimisticEnabled(catalog: AutomationCatalog) {
  const t = useMobileTranslation()
  const [requested, setRequested] = useState<ReadonlyMap<string, boolean>>(new Map())
  async function toggle(row: MobileAutomationRow, value: boolean) {
    const id = row.automation.id
    setRequested((previous) => new Map(previous).set(id, value))
    const outcome: { attempted: boolean; saved: boolean; failure: unknown } = {
      attempted: false,
      saved: false,
      failure: null
    }
    await catalog.perform(
      async (client) => {
        outcome.attempted = true
        try {
          return automationUpdateWrite.interpret(
            await automationUpdateWrite.request(
              client,
              {
                id,
                updates: { enabled: value },
                expectedOwner: toAutomationOwnerPrecondition(row.item.selector)
              },
              UPDATE_OPTIONS
            )
          )
        } catch (failure) {
          outcome.failure = failure
          throw failure
        }
      },
      ({ automation }) => {
        outcome.saved = true
        catalog.setRows((previous) =>
          previous.map((entry) => (entry.automation.id === id ? { ...entry, automation } : entry))
        )
      }
    )
    setRequested((previous) => {
      const next = new Map(previous)
      next.delete(id)
      return next
    })
    if (outcome.attempted && !outcome.saved) {
      // The alert carries the failure, so the catalog need not keep it.
      catalog.setError(null)
      Alert.alert(
        t('home.automationsTab.toggleFailed', 'Couldn’t update {{name}}', {
          name: row.automation.name
        }),
        outcome.failure === null
          ? automationOutcomeUnknownMessage(t)
          : automationErrorMessage(outcome.failure, t)
      )
    }
  }
  const toggleRef = useRef(toggle)
  useLayoutEffect(() => {
    toggleRef.current = toggle
  })
  const stableToggle = useCallback((row: MobileAutomationRow, value: boolean) => {
    void toggleRef.current(row, value)
  }, [])
  return {
    valueOf: (row: MobileAutomationRow) =>
      requested.get(row.automation.id) ?? row.automation.enabled,
    toggle: stableToggle
  }
}

function AutomationsEmpty(props: { title: string; message: string }) {
  return <MobileStateView icon={CalendarClock} title={props.title} message={props.message} />
}

const stylesSheet = themedStyleSheet(() => ({
  content: { flexGrow: 1, paddingHorizontal: spacing.lgx },
  // Leave room for the group shadows inside the animated clipping bounds.
  schedule: { marginHorizontal: -spacing.lgx, marginBottom: -spacing.md },
  groups: { paddingHorizontal: spacing.lgx, paddingBottom: spacing.md }
}))
