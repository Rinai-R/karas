import { useQueryClient } from '@tanstack/react-query'
import { Laptop, Plus } from 'lucide-react-native'
import { useCallback, useState } from 'react'
import { Alert, Animated as ScrollAnimated, RefreshControl, View } from 'react-native'
import { NavBarButton } from '../../components/nav-bar/NavBarButton'
import { ActionSheetModal } from '../../components/sheets/ActionSheetModal'
import { ConfirmModal } from '../../components/sheets/ConfirmModal'
import { SheetPrimaryButton } from '../../components/sheets/SheetPrimaryButton'
import { getHostListActionSheetActions } from '../../host-list-action-sheet-actions'
import type { HostCatalogEntry, HostProfile } from '../../host-catalog/host-profile'
import { removeHostAndCloseClient } from '../../host-catalog/host-removal-lifecycle'
import { loadHostCatalog } from '../../host-catalog/host-store'
import { useOpenMobileHostEdit } from '../../host-screen/identity/use-open-mobile-host-edit'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useResponsiveLayout } from '../../layout/responsive-layout'
import { triggerError, triggerMediumImpact } from '../../platform/haptics/haptics'
import { layout, spacing } from '../../theme/mobile-theme'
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
import { MobileHomeHostList } from '../MobileHomeHostList'
import type { MobileHomeData } from '../use-mobile-home-data'
import { MobileHomeTabEmpty } from './MobileHomeTabEmpty'
import { MobileHomeTabHeader, useMobileHomeTabTitle } from './MobileHomeTabHeader'

/** Dedicated Computers / remote control tab: manage paired desktops, connection paths, and add new ones. */
export function MobileHomeComputersTab(props: {
  data: MobileHomeData
  bottomInset: number
  onAddComputer: () => void
}) {
  const { data, onAddComputer } = props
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
        router.push(`/h/${host.id}`)
      }
    },
    [onAddComputer, router, setHostCatalog, t]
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
      setConfirmRemove(null)
      setHostCatalog(await loadHostCatalog())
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
      trailing={
        <NavBarButton
          icon={Plus}
          accessibilityLabel={t('home.addComputer.title', 'Add computer')}
          onPress={onAddComputer}
        />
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

  return (
    <>
      {header}
      {!data.hostCatalogLoaded ? null : data.sortedHostCatalog.length === 0 ? (
        <View style={[styles.emptyWrap, wide, { paddingBottom: props.bottomInset }]}>
          <MobileHomeTabEmpty
            centred
            icon={Laptop}
            title={t('home.computers.emptyTitle', 'No computers yet')}
            message={t(
              'home.computers.emptyBody',
              'Connect a computer over relay, LAN, or QR code to control your bots and sessions.'
            )}
          />
          <View style={styles.emptyAction}>
            <SheetPrimaryButton
              icon={Plus}
              label={t('home.addComputer.title', 'Add computer')}
              onPress={onAddComputer}
            />
          </View>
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
          <View style={styles.content}>
            <MobileHomeHostList
              first
              autoConnectHostIds={data.autoConnectHostIds}
              hostAttempts={data.hostAttempts}
              hostLastConnected={data.hostLastConnected}
              hostConnections={data.hostConnections}
              hosts={data.sortedHostCatalog}
              hostStates={data.hostStates}
              needsYouByHost={data.needsYouByHost}
              worktreeInfo={data.worktreeInfo}
              onOpen={openHost}
              onOpenActions={openHostActions}
              onPairDesktop={onAddComputer}
            />
          </View>
        </ScrollAnimated.ScrollView>
      )}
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

const stylesSheet = themedStyleSheet(() => ({
  emptyWrap: { flex: 1, paddingHorizontal: spacing.lg },
  emptyAction: { paddingBottom: spacing.md },
  list: { flexGrow: 1 },
  content: { paddingHorizontal: layout.screenInset }
}))
