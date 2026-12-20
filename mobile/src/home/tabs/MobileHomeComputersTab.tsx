import { useQueryClient } from '@tanstack/react-query'
import { Laptop, LockKeyhole, Plus } from 'lucide-react-native'
import { useCallback, useLayoutEffect, useState } from 'react'
import { Alert, Animated as ScrollAnimated, RefreshControl, Text, View } from 'react-native'
import { MotionPressable } from '../../components/MotionPressable'
import { MobileStateView } from '../../components/feedback/MobileStateView'
import { AutoHeight } from '../../components/motion/AutoHeight'
import { OptionPager, useOptionPager } from '../../components/bottom-drawer/BottomDrawer'
import { ActionSheetModal } from '../../components/sheets/ActionSheetModal'
import { ConfirmModal } from '../../components/sheets/ConfirmModal'
import { getHostListActionSheetActions } from '../../host-list-action-sheet-actions'
import type { HostCatalogEntry, HostProfile } from '../../host-catalog/host-profile'
import { removeHostAndCloseClient } from '../../host-catalog/host-removal-lifecycle'
import { loadHostCatalog } from '../../host-catalog/host-store'
import { useOpenMobileHostEdit } from '../../host-screen/identity/use-open-mobile-host-edit'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useResponsiveLayout } from '../../layout/responsive-layout'
import { triggerError, triggerMediumImpact } from '../../platform/haptics/haptics'
import { radii, spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import {
  useDisconnectHostClient,
  useForceReconnect,
  useForgetHostClient
} from '../../transport/connection/host-client-hooks'
import { mobileConnectionPathLabel } from '../../transport/connection/mobile-connection-path-label'
import { resolveHomeHostConnectionState } from '../../transport/hosts/home-host-auto-connect'
import { hostEndpointLabel } from '../../transport/hosts/host-endpoint-label'
import type { HomeBotRow } from '../bots/home-bot-rows'
import { MobileComputerDetails } from '../MobileComputerDetails'
import { MobileHomeHostList } from '../MobileHomeHostList'
import type { MobileHomeData } from '../use-mobile-home-data'
import { MobileHomeTabEmpty } from './MobileHomeTabEmpty'
import { MobileHomeTabHeader, useMobileHomeTabTitle } from './MobileHomeTabHeader'

/** Dedicated Computers / remote control tab: manage paired desktops, connection paths, and add new ones. */
export function MobileHomeComputersTab(props: {
  data: MobileHomeData
  bottomInset: number
  onAddComputer: () => void
  detailHostId: string | null
  onDetailChange: (hostId: string | null) => void
  onOpenBot: (row: HomeBotRow) => void
}) {
  const { data, onAddComputer, detailHostId, onDetailChange } = props
  const { router, setHostCatalog } = data
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const { isWideLayout, contentMaxWidth } = useResponsiveLayout()
  const tabTitle = useMobileHomeTabTitle()
  const queryClient = useQueryClient()
  const openMobileHostEdit = useOpenMobileHostEdit()
  const disconnectHostClient = useDisconnectHostClient()
  const forgetHostClient = useForgetHostClient()
  const forceReconnectHost = useForceReconnect()
  const [refreshing, setRefreshing] = useState(false)
  const [actionTarget, setActionTarget] = useState<HostProfile | null>(null)
  const [confirmRemove, setConfirmRemove] = useState<{ id: string; name: string } | null>(null)

  const pager = useOptionPager<string>()
  const { page, open, close, forget } = pager
  const detailHost = page ? data.hostCatalog.find((host) => host.id === page && host.profile) : null
  useLayoutEffect(() => {
    if (
      (page && !detailHost) ||
      (detailHostId &&
        detailHostId !== page &&
        !data.hostCatalog.some((host) => host.id === detailHostId && host.profile))
    ) {
      forget()
      onDetailChange(null)
    } else if (detailHostId && detailHostId !== page) {
      open(detailHostId)
    } else if (!detailHostId && page) {
      close()
    }
  }, [close, data.hostCatalog, detailHost, detailHostId, forget, onDetailChange, open, page])

  const openHost = useCallback(
    (host: HostCatalogEntry) => {
      if (host.credentialStatus === 'missing') {
        onAddComputer()
      } else if (host.credentialStatus === 'temporarily-unavailable') {
        void loadHostCatalog()
          .then(setHostCatalog)
          .catch(() =>
            Alert.alert(
              t('home.screen.pairingCheckFailed', 'Could not check pairing'),
              t('home.screen.tryAgain', 'Please try again.')
            )
          )
      } else {
        onDetailChange(host.id)
      }
    },
    [onAddComputer, onDetailChange, setHostCatalog, t]
  )

  const openHostActions = useCallback((host: HostCatalogEntry) => {
    triggerMediumImpact()
    if (host.profile) {
      setActionTarget(host.profile)
    } else {
      setConfirmRemove(host)
    }
  }, [])

  async function handleRemove(): Promise<void> {
    if (!confirmRemove) {
      return
    }
    const host = confirmRemove
    try {
      await removeHostAndCloseClient(host.id, forgetHostClient, queryClient)
      if (detailHostId === host.id) {
        onDetailChange(null)
      }
      setConfirmRemove(null)
      setHostCatalog((catalog) => catalog?.filter((entry) => entry.id !== host.id) ?? null)
    } catch {
      setConfirmRemove(host)
      triggerError()
      Alert.alert(
        t('home.screen.removeComputerFailed', 'Couldn’t remove computer'),
        t('home.screen.tryAgain', 'Please try again.')
      )
    }
  }

  const header = (
    <MobileHomeTabHeader
      large
      title={t('home.tabs.computers', 'Computers')}
      tabTitle={tabTitle}
      subtitle={
        data.hostCatalogAuthoritative ? (
          <>
            <View
              style={[
                styles.dot,
                {
                  backgroundColor: data.connectedHosts.length
                    ? colors.statusGreen
                    : colors.textMuted
                }
              ]}
            />
            <Text style={styles.summary}>
              {t('home.computers.online', '{{count}} online', {
                count: data.connectedHosts.length
              })}
            </Text>
            <Text style={styles.summary}> · </Text>
            <LockKeyhole size={13} color={colors.textSecondary} />
            <Text style={styles.summary}>
              {t('home.computers.encrypted', 'End-to-end encrypted')}
            </Text>
          </>
        ) : null
      }
      trailing={
        <MotionPressable
          accessibilityRole="button"
          hitSlop={2}
          style={styles.add}
          accessibilityLabel={t('home.addComputer.title', 'Add computer')}
          onPress={onAddComputer}
        >
          <Plus size={21} color={colors.textPrimary} strokeWidth={1.75} />
        </MotionPressable>
      }
    />
  )

  const wide = isWideLayout && {
    maxWidth: contentMaxWidth,
    width: '100%' as const,
    alignSelf: 'center' as const
  }

  const actionTargetPath = actionTarget ? data.hostConnections[actionTarget.id]?.path : undefined
  const actionTargetConnected =
    actionTarget != null && data.hostStates[actionTarget.id] === 'connected'

  const main = (
    <>
      {header}
      {!data.hostCatalogLoaded ? (
        <MobileStateView
          loading
          title={t('common.loading', 'Loading…')}
          bottomInset={props.bottomInset}
        />
      ) : !data.hostCatalogAuthoritative ? (
        <View style={[styles.emptyWrap, wide]}>
          <MobileHomeTabEmpty
            centred
            icon={Laptop}
            title={t('home.screen.pairingCheckFailed', 'Could not check pairing')}
            message={t('home.screen.tryAgain', 'Please try again.')}
            action={{
              label: t('app.pairScan.retry', 'Try again'),
              onPress: () =>
                void loadHostCatalog()
                  .then(setHostCatalog)
                  .catch(() => triggerError())
            }}
            bottomInset={props.bottomInset}
          />
        </View>
      ) : data.sortedHostCatalog.length === 0 ? (
        <View style={[styles.emptyWrap, wide]}>
          <MobileHomeTabEmpty
            centred
            icon={Laptop}
            title={t('home.computers.emptyTitle', 'No computers yet')}
            message={t(
              'home.computers.emptyBody',
              'Connect a computer over relay, LAN, or QR code to control your bots and sessions.'
            )}
            action={{
              icon: Plus,
              label: t('home.addComputer.title', 'Add computer'),
              onPress: onAddComputer
            }}
            bottomInset={props.bottomInset}
          />
        </View>
      ) : (
        <ScrollAnimated.ScrollView
          {...tabTitle.scrollProps}
          contentContainerStyle={[styles.list, wide, { paddingBottom: props.bottomInset }]}
          refreshControl={
            <RefreshControl
              refreshing={refreshing}
              onRefresh={() => {
                setRefreshing(true)
                void data.refreshAgents().finally(() => setRefreshing(false))
              }}
              tintColor={colors.textSecondary}
              colors={[colors.textSecondary]}
            />
          }
        >
          <AutoHeight>
            <View style={styles.content}>
              <MobileHomeHostList
                data={data}
                onOpen={openHost}
                onOpenActions={openHostActions}
                onPairDesktop={onAddComputer}
              />
            </View>
          </AutoHeight>
        </ScrollAnimated.ScrollView>
      )}
    </>
  )

  return (
    <>
      <OptionPager
        fill
        pager={pager}
        main={main}
        page={
          detailHost ? (
            <MobileComputerDetails
              key={detailHost.id}
              host={detailHost}
              bottomInset={props.bottomInset}
              data={data}
              onBack={() => onDetailChange(null)}
              onMore={() => openHostActions(detailHost)}
              onReconnect={
                forceReconnectHost ? () => void forceReconnectHost(detailHost.id) : undefined
              }
              onPair={onAddComputer}
              onOpenBot={props.onOpenBot}
              onRemove={() => setConfirmRemove({ id: detailHost.id, name: detailHost.name })}
            />
          ) : null
        }
      />
      <ActionSheetModal
        visible={actionTarget != null}
        title={actionTarget?.name}
        message={
          actionTarget
            ? [
                [
                  actionTargetConnected && actionTargetPath
                    ? mobileConnectionPathLabel(actionTargetPath, t)
                    : null,
                  hostEndpointLabel(actionTarget.endpoint, t)
                ]
                  .filter(Boolean)
                  .join(' · '),
                actionTarget.relay
                  ? null
                  : t(
                      'home.computers.sameNetworkOnly',
                      'Connects on the same Wi-Fi or Tailscale. Connect via relay to access from anywhere.'
                    )
              ]
                .filter(Boolean)
                .join('\n')
            : undefined
        }
        actions={getHostListActionSheetActions({
          host: actionTarget,
          state: actionTarget
            ? resolveHomeHostConnectionState(
                actionTarget.id,
                data.hostStates[actionTarget.id],
                data.autoConnectHostIds
              )
            : 'disconnected',
          hasEverConnected: actionTarget
            ? (data.hostLastConnected[actionTarget.id] ?? null) != null
            : false,
          onDismiss: () => setActionTarget(null),
          onReconnect: (hostId) => void forceReconnectHost?.(hostId),
          onDisconnect: disconnectHostClient,
          onDiagnostics: (hostId) =>
            router.push({ pathname: '/connection-log', params: { hostId } }),
          onEdit: openMobileHostEdit,
          onRemove: (host) => setConfirmRemove(host),
          t
        })}
        onClose={() => setActionTarget(null)}
      />
      <ConfirmModal
        visible={confirmRemove != null}
        title={t('home.screen.removeComputerTitle', 'Remove computer')}
        message={t(
          'home.screen.removeComputerMessage',
          'Remove “{{name}}”? You can pair it again later.',
          { name: confirmRemove?.name }
        )}
        confirmLabel={t('common.remove', 'Remove')}
        destructive
        onConfirm={() => void handleRemove()}
        onCancel={() => setConfirmRemove(null)}
      />
    </>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  add: {
    width: 44,
    height: 44,
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: colors.glassVeil,
    borderRadius: radii.pill,
    borderColor: colors.cardTopRim,
    borderWidth: 1,
    boxShadow: '0px 4px 12px rgba(15, 28, 56, 0.06)'
  },
  dot: { width: 7, height: 7, borderRadius: radii.pill },
  summary: { ...type.footnote, color: colors.textSecondary, flexShrink: 1 },
  emptyWrap: { flex: 1, paddingHorizontal: spacing.lg },
  list: { flexGrow: 1 },
  content: { paddingHorizontal: spacing.lgx }
}))
