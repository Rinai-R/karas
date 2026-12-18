import { useCallback, useRef, useState } from 'react'
import { View, BackHandler, Platform, ScrollView, Text, type HostInstance } from 'react-native'
import { startRemotePairing } from './remote-pairing'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { useFocusEffect, useRouter } from 'expo-router'
import { ChevronLeft, CircleAlert, ShieldCheck } from 'lucide-react-native'
import { resolvePairingPeerIdentity } from './pairing-peer-identity'
import type { PairConfirmRouteState } from './pair-confirm-state'
import {
  startPreProfilePairing,
  type PreProfilePairingAttempt
} from './pre-profile-pairing-coordinator'
import type { ConnectionLogEntry } from '../diagnostics/connection/connection-log-types'
import { useRefreshHostClient } from '../transport/connection/host-client-hooks'
import { spacing, typography } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { formatConnectionLogHistory } from '../diagnostics/connection-diagnostics-report'
import { MobileStateView } from '../components/feedback/MobileStateView'
import { MotionPressable } from '../components/MotionPressable'
import { NavBar } from '../components/nav-bar/NavBar'
import { NavBarButton } from '../components/nav-bar/NavBarButton'
import {
  loadMobileOnboardingSteps,
  mobileOnboardingDestination
} from '../onboarding/mobile-onboarding-plan'
import { PAIRING_SUCCESS_HOLD_MS, PairingProgress, waitForBeat } from './pairing-visuals'
import { triggerError, triggerSuccess } from '../platform/haptics/haptics'
import { getPairingFailureMessage } from './pairing-failure-message'
import { PairingPage, pairingStylesSheet } from './PairingPage'

type Status = 'awaiting-confirm' | 'connecting' | 'error'

// Bound initial pairing at ~25s (one connect timeout plus retry) so broken routes show an actionable error/log; live RPC retries indefinitely.
const PAIRING_OVERALL_TIMEOUT_MS = 25_000

export function PairConfirmation({
  routeState,
  serverName,
  onCancel,
  retryLabel
}: {
  routeState: PairConfirmRouteState
  serverName?: string | null
  onCancel: () => void
  retryLabel?: string
}) {
  const styles = useThemedStyles(stylesSheet)
  const page = useThemedStyles(pairingStylesSheet)
  const t = useMobileTranslation()
  const router = useRouter()
  const refreshHostClient = useRefreshHostClient()
  const insets = useSafeAreaInsets()
  const [status, setStatus] = useState<Status>('awaiting-confirm')
  const [paired, setPaired] = useState(false)
  const [verification, setVerification] = useState<string | null>(null)
  const [errorMessage, setErrorMessage] = useState('')
  const [logs, setLogs] = useState<ConnectionLogEntry[]>([])
  // Ref keeps RPC callback logs current and batches bursty state updates.
  const logsRef = useRef<ConnectionLogEntry[]>([])
  const mountedRef = useRef(true)
  const activePairingAttemptRef = useRef<PreProfilePairingAttempt | null>(null)

  const offer = routeState.offer
  const remote = offer?.remote
  const peerIdentity = offer ? resolvePairingPeerIdentity(offer) : null
  const invalidOffer =
    routeState.kind === 'error'
      ? routeState.errorMessage
      : offer?.scope === 'runtime'
        ? t(
            'app.pairScan.runtimeAccessLink',
            'This link is for another Orca app. Scan the code in Settings → Mobile on your computer, or run orca pair --mobile on your server.'
          )
        : !peerIdentity?.fingerprint || (remote && Platform.OS === 'web')
          ? t('connection.pairConfirmState.invalidCode', 'Not a valid pairing code')
          : null
  const resolvedStatus = invalidOffer ? 'error' : status
  const resolvedErrorMessage = invalidOffer ?? errorMessage

  const cancel = useCallback(() => {
    mountedRef.current = false
    activePairingAttemptRef.current?.dispose()
    activePairingAttemptRef.current = null
    onCancel()
  }, [onCancel])

  useFocusEffect(
    useCallback(() => {
      const subscription = BackHandler.addEventListener('hardwareBackPress', () => {
        cancel()
        return true
      })
      return () => subscription.remove()
    }, [cancel])
  )

  const setPairConfirmRootRef = useCallback((node: HostInstance | null): void => {
    if (node !== null) {
      mountedRef.current = true
      return
    }
    // Dispose pairing on route detach: attempts can outlive the visible screen, before passive cleanup.
    mountedRef.current = false
    activePairingAttemptRef.current?.dispose()
    activePairingAttemptRef.current = null
  }, [])

  async function confirm() {
    if (!offer || invalidOffer || !mountedRef.current || activePairingAttemptRef.current) {
      return
    }
    if (
      (offer.relay && offer.relay.inviteExpiresAt <= Date.now()) ||
      (remote && remote.expiresAt <= Date.now())
    ) {
      setStatus('error')
      setErrorMessage(
        t(
          'app.pairing.codeExpired',
          'This code expired or was already used. Show a new one on your computer.'
        )
      )
      return
    }
    setStatus('connecting')
    logsRef.current = []
    setLogs([])

    const onLog = (entry: ConnectionLogEntry) => {
      if (!mountedRef.current || activePairingAttemptRef.current !== attempt) {
        return
      }
      logsRef.current = [...logsRef.current, entry]
      setLogs(logsRef.current)
    }
    const attempt: PreProfilePairingAttempt = remote
      ? startRemotePairing({ offer, onLog, showCode: setVerification })
      : startPreProfilePairing({
          offer,
          timeoutMs: PAIRING_OVERALL_TIMEOUT_MS,
          connectOptions: { onLog }
        })
    activePairingAttemptRef.current = attempt
    try {
      const { hostId } = await attempt.result
      const attemptIsCurrent = activePairingAttemptRef.current === attempt
      attempt.dispose()
      if (activePairingAttemptRef.current === attempt) {
        activePairingAttemptRef.current = null
      }
      if (!mountedRef.current || !attemptIsCurrent) {
        return
      }
      // Re-pair reuses host id; close cached client so it reloads the persisted endpoint/relay (STA-1840).
      refreshHostClient(hostId)
      setPaired(true)
      triggerSuccess()
      const [onboardingSteps] = await Promise.all([
        loadMobileOnboardingSteps(),
        waitForBeat(PAIRING_SUCCESS_HOLD_MS)
      ])
      if (!mountedRef.current) {
        return
      }
      if (onboardingSteps.length > 0) {
        router.replace(mobileOnboardingDestination(onboardingSteps, hostId))
      } else {
        router.dismissTo({ pathname: '/', params: { pairedComputer: hostId } })
      }
    } catch (err) {
      const timedOut = attempt.timedOut
      const attemptIsCurrent = activePairingAttemptRef.current === attempt
      attempt.dispose()
      if (activePairingAttemptRef.current === attempt) {
        activePairingAttemptRef.current = null
      }
      if (!mountedRef.current || !attemptIsCurrent) {
        return
      }
      triggerError()
      setStatus('error')
      setErrorMessage(
        remote && remote.expiresAt > Date.now()
          ? t(
              'app.pairConfirm.remoteFailed',
              'Remote pairing failed. Check the server address and internet connection, then scan a new code.'
            )
          : remote
            ? t(
                'app.pairing.codeExpired',
                'This code expired or was already used. Show a new one on your computer.'
              )
            : getPairingFailureMessage({
                screen: 'confirm',
                error: err,
                timedOut,
                timeoutMs: PAIRING_OVERALL_TIMEOUT_MS,
                t
              })
      )
    }
  }

  let body
  if (offer && peerIdentity && resolvedStatus === 'awaiting-confirm') {
    return (
      <View ref={setPairConfirmRootRef} style={styles.container}>
        <PairingPage
          title={t('app.pairConfirm.title', 'Confirm pairing')}
          icon={ShieldCheck}
          heading={
            serverName
              ? t('app.pairConfirm.pairNamedServer', 'Pair with {{server}}?', {
                  server: serverName
                })
              : t('app.pairConfirm.pairThisComputer', 'Pair with this computer?')
          }
          message={t(
            'app.pairConfirm.checkIdentity',
            'Check the address and key fingerprint. Only pair with a computer you trust.'
          )}
          onBack={cancel}
        >
          <View style={page.card}>
            {peerIdentity.endpointHost ? (
              <View style={page.identity}>
                <Text style={page.hint}>{t('app.pairConfirm.addressLabel', 'Address')}</Text>
                <Text selectable style={page.endpoint}>
                  {peerIdentity.endpointHost}
                </Text>
              </View>
            ) : null}
            {offer.relay ? (
              <View style={[page.identity, page.separated]}>
                <Text style={page.hint}>{t('home.addComputer.relayUrlLabel', 'Relay server')}</Text>
                <Text selectable style={page.endpoint}>
                  {offer.relay.directorUrl}
                </Text>
                {offer.relay.cellUrl !== offer.relay.directorUrl ? (
                  <Text selectable style={page.endpoint}>
                    {offer.relay.cellUrl}
                  </Text>
                ) : null}
              </View>
            ) : null}
            <View style={[page.identity, page.separated]}>
              <Text style={page.hint}>
                {t('app.pairConfirm.keyFingerprintLabel', 'Key fingerprint')}
              </Text>
              <Text selectable style={page.fingerprint}>
                {peerIdentity.fingerprint}
              </Text>
            </View>
          </View>
          {remote ? (
            <View style={[page.identity, page.separated]}>
              <Text style={page.hint}>
                {t('app.pairConfirm.remoteServer', 'Remote access server')}
              </Text>
              <Text selectable style={page.endpoint}>
                {remote.server}
              </Text>
              <Text style={page.hint}>
                {t(
                  'app.pairConfirm.remoteConsent',
                  'Allow this server to connect your devices when the local network is unavailable. Traffic stays end-to-end encrypted.'
                )}
              </Text>
            </View>
          ) : null}
          <View style={page.actions}>
            <MotionPressable
              accessibilityRole="button"
              style={[page.button, page.primary]}
              onPress={() => void confirm()}
            >
              <Text style={page.primaryText}>
                {remote
                  ? t('app.pairConfirm.enableRemote', 'Pair with remote access')
                  : t('app.pairConfirm.confirmAndPair', 'Confirm and pair')}
              </Text>
            </MotionPressable>
            <MotionPressable accessibilityRole="button" style={page.button} onPress={cancel}>
              <Text style={page.buttonText}>
                {t('app.pairConfirm.mismatch', 'Doesn’t match, go back')}
              </Text>
            </MotionPressable>
          </View>
        </PairingPage>
      </View>
    )
  } else if (resolvedStatus === 'connecting') {
    body = (
      <View style={[styles.centered, { paddingBottom: insets.bottom }]}>
        {verification && remote ? (
          <View style={page.identity} accessibilityLiveRegion="polite">
            <Text style={page.heading}>
              {t('app.pairConfirm.verifyRemote', 'Enter this code on your computer')}
            </Text>
            <Text style={page.fingerprint} accessibilityLabel={verification.split('').join(' ')}>
              {verification.slice(0, 4)} {verification.slice(4)}
            </Text>
            <Text style={page.hint}>{remote.server}</Text>
          </View>
        ) : (
          <PairingProgress
            succeeded={paired}
            connectingLabel={t('app.pairConfirm.connecting', 'Connecting…')}
            labelStyle={styles.connectingText}
          />
        )}
      </View>
    )
  } else {
    // Scrolls so an opened log never pushes Back to home off screen.
    body = (
      <ScrollView contentContainerStyle={styles.scrollFill}>
        <MobileStateView
          icon={CircleAlert}
          title={t('app.pairScan.couldNotPair', 'Couldn’t pair')}
          message={resolvedErrorMessage}
          details={logs.length > 0 ? formatConnectionLogHistory(logs) : null}
          action={{
            label: retryLabel ?? t('app.pairConfirm.backToHome', 'Back to home'),
            onPress: cancel
          }}
          bottomInset={insets.bottom}
        />
      </ScrollView>
    )
  }

  return (
    <View ref={setPairConfirmRootRef} style={[styles.container, { paddingTop: insets.top }]}>
      <NavBar
        leading={
          <NavBarButton
            icon={ChevronLeft}
            accessibilityLabel={t('common.back', 'Back')}
            onPress={cancel}
          />
        }
      />
      {body}
    </View>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  container: {
    flex: 1,
    backgroundColor: colors.bgBase
  },
  scrollFill: { flexGrow: 1 },
  centered: {
    flex: 1,
    alignItems: 'center',
    justifyContent: 'center'
  },
  connectingText: {
    color: colors.textSecondary,
    fontSize: typography.bodySize,
    marginTop: spacing.lg
  }
}))
