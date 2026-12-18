import * as reticle from '../src/pairing/pairing-scan-reticle-dimensions'
import { useState, useRef, useCallback, useEffect } from 'react'
import {
  AppState,
  BackHandler,
  View,
  Text,
  Linking,
  ScrollView,
  StyleSheet,
  type LayoutChangeEvent
} from 'react-native'
import Svg, { Defs, LinearGradient, Rect, Stop } from 'react-native-svg'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { CameraView, useCameraPermissions } from 'expo-camera'
import { useFocusEffect, useLocalSearchParams, useRouter } from 'expo-router'
import {
  CameraOff,
  ChevronLeft,
  CircleAlert,
  Clipboard as ClipboardIcon
} from 'lucide-react-native'
import { decodePairingUrl } from '../src/pairing/pairing'
import { getPairingScanErrorMessage } from '../src/pairing/pairing-scan-error-message'
import type { PairingOffer } from '../../src/shared/remote-runtime/pairing/mobile-relay-pairing-offer'
import { PairCodeEntry } from '../src/pairing/PairCodeEntry'
import { PairConfirmation } from '../src/pairing/PairConfirmation'
import { spacing, pressedStyle } from '../src/theme/mobile-theme'
import { useThemedStyles } from '../src/theme/themed-styles'
import { useMobileTranslation } from '../src/i18n/use-mobile-translation'
import { MotionPressable } from '../src/components/MotionPressable'
import { NavBar } from '../src/components/nav-bar/NavBar'
import { NavBarButton } from '../src/components/nav-bar/NavBarButton'
import { MobileStateView } from '../src/components/feedback/MobileStateView'
import { CAMERA_INK, pairScanStylesSheet } from '../src/pair-scan-styles'
import { SCAN_DECODE_BEAT_MS, ScanReticle, waitForBeat } from '../src/pairing/pairing-visuals'
import { triggerError, triggerSelection } from '../src/platform/haptics/haptics'

export default function PairScanScreen() {
  const { method } = useLocalSearchParams<{ method?: string | string[] }>()
  const router = useRouter()
  const t = useMobileTranslation()
  // Scans and pasted offers stay in memory. A deep link cannot supply a preapproved code.
  const [offer, setOffer] = useState<PairingOffer | null>(null)
  const [paste, setPaste] = useState(false)
  useFocusEffect(
    useCallback(() => {
      if (!paste || offer) {
        return
      }
      const subscription = BackHandler.addEventListener('hardwareBackPress', () => {
        setPaste(false)
        return true
      })
      return () => subscription.remove()
    }, [offer, paste])
  )
  if (offer) {
    return (
      <PairConfirmation
        routeState={{ kind: 'ready', offer, errorMessage: '' }}
        onCancel={() => setOffer(null)}
        retryLabel={t('app.pairScan.retry', 'Try again')}
      />
    )
  }
  if (method === 'code' || method === 'direct' || method === 'relay') {
    return <PairCodeEntry method={method} onBack={() => router.back()} onOffer={setOffer} />
  }
  if (paste) {
    return <PairCodeEntry method="code" onBack={() => setPaste(false)} onOffer={setOffer} />
  }
  return <PairCamera onOffer={setOffer} onPaste={() => setPaste(true)} />
}

function PairCamera({
  onOffer,
  onPaste
}: {
  onOffer: (offer: PairingOffer) => void
  onPaste: () => void
}) {
  const styles = useThemedStyles(pairScanStylesSheet)
  const t = useMobileTranslation()
  const router = useRouter()
  const insets = useSafeAreaInsets()
  const [permission, requestPermission, getPermission] = useCameraPermissions()
  const [decoded, setDecoded] = useState(false)
  const [errorMessage, setErrorMessage] = useState('')
  const [cameraAsked, setCameraAsked] = useState(false)
  const [cameraBounds, setCameraBounds] = useState({ width: 0, height: 0 })
  const processingRef = useRef(false)
  const [focused, setFocused] = useState(true)
  useFocusEffect(
    useCallback(() => {
      setFocused(true)
      return () => setFocused(false)
    }, [])
  )

  useEffect(() => {
    const subscription = AppState.addEventListener('change', (state) => {
      if (state === 'active') {
        void getPermission().catch(() => {})
      }
    })
    return () => subscription.remove()
  }, [getPermission])

  const handleBarCodeScanned = useCallback(
    ({ data }: { data: string }) => {
      if (processingRef.current) {
        return
      }
      processingRef.current = true

      const offer = decodePairingUrl(data)
      if (!offer) {
        triggerError()
        setErrorMessage(getPairingScanErrorMessage(data, t))
        return
      }
      setDecoded(true)
      triggerSelection()
      void waitForBeat(SCAN_DECODE_BEAT_MS).then(() => onOffer(offer))
    },
    [onOffer, t]
  )

  const cameraUndecided = permission !== null && !permission.granted && permission.canAskAgain
  useEffect(() => {
    if (focused && cameraUndecided && !cameraAsked && !processingRef.current) {
      void requestPermission()
        .catch(() => {})
        .finally(() => setCameraAsked(true))
    }
  }, [cameraAsked, cameraUndecided, focused, requestPermission])

  const handleCameraLayout = useCallback((event: LayoutChangeEvent) => {
    const { width, height } = event.nativeEvent.layout
    const nextBounds = {
      width: Math.round(width),
      height: Math.round(height)
    }
    setCameraBounds((currentBounds) =>
      currentBounds.width === nextBounds.width && currentBounds.height === nextBounds.height
        ? currentBounds
        : nextBounds
    )
  }, [])

  function retry() {
    setErrorMessage('')
    processingRef.current = false
  }

  const pasteAction = {
    label: t('app.pairScan.pasteCode', 'Paste code'),
    onPress: onPaste
  }
  // Keep QR guide square even on rectangular iPad previews.
  const reticleSize = Math.min(
    Math.round(Math.min(cameraBounds.width, cameraBounds.height) * reticle.SCALE),
    reticle.MAX_SIZE
  )

  let body
  if (errorMessage) {
    body = (
      <ScrollView contentContainerStyle={styles.scrollFill}>
        <MobileStateView
          icon={CircleAlert}
          title={t('app.pairScan.couldNotPair', 'Couldn’t pair')}
          message={errorMessage}
          secondaryAction={pasteAction}
          action={{ label: t('app.pairScan.retry', 'Try again'), onPress: retry }}
          bottomInset={insets.bottom}
        />
      </ScrollView>
    )
  } else if (permission && !permission.granted && (!permission.canAskAgain || cameraAsked)) {
    body = (
      <MobileStateView
        icon={CameraOff}
        title={t('app.pairScan.cameraOff', 'Camera is off')}
        message={t(
          'app.pairScan.allowCameraOrPaste',
          'Allow the camera to scan, or paste the code.'
        )}
        secondaryAction={pasteAction}
        action={
          permission.canAskAgain
            ? {
                label: t('app.pairScan.allowCamera', 'Allow camera'),
                onPress: () => void requestPermission()
              }
            : {
                label: t('app.pairScan.openSettings', 'Open Settings'),
                onPress: () => void Linking.openSettings()
              }
        }
        bottomInset={insets.bottom}
      />
    )
  } else {
    body = (
      <View style={styles.camera} onLayout={handleCameraLayout}>
        {permission?.granted && focused ? (
          <>
            <CameraView
              style={StyleSheet.absoluteFill}
              facing="back"
              barcodeScannerSettings={{ barcodeTypes: ['qr'] }}
              onBarcodeScanned={decoded ? undefined : handleBarCodeScanned}
            />
            <ScanReticle size={reticleSize} decoded={decoded} />
          </>
        ) : null}
        <View style={[styles.cameraFoot, { paddingBottom: insets.bottom + spacing.lg }]}>
          <CameraFootFade />
          <Text style={styles.cameraHint}>
            {t('app.pairScan.pointAtCode', 'Point at the code in Orca on your computer')}
          </Text>
          <MotionPressable
            style={({ pressed }) => [styles.cameraPaste, pressed && pressedStyle]}
            disabled={decoded}
            onPress={pasteAction.onPress}
            accessibilityRole="button"
          >
            <ClipboardIcon size={17} color={CAMERA_INK} strokeWidth={2} />
            <Text style={styles.cameraPasteLabel}>{pasteAction.label}</Text>
          </MotionPressable>
        </View>
      </View>
    )
  }

  return (
    <View style={[styles.container, { paddingTop: insets.top }]}>
      <NavBar
        leading={
          <NavBarButton
            icon={ChevronLeft}
            accessibilityLabel={t('common.back', 'Back')}
            onPress={() => router.back()}
          />
        }
        title={t('app.pairScan.scanCode', 'Scan code')}
      />
      {body}
    </View>
  )
}

// The camera never takes the app's theme: what sits on it is light text over a dark fade.
function CameraFootFade() {
  return (
    <View pointerEvents="none" style={StyleSheet.absoluteFill}>
      <Svg width="100%" height="100%">
        <Defs>
          <LinearGradient id="pair-scan-foot-fade" x1="0" y1="0" x2="0" y2="1">
            <Stop offset="0" stopColor="#000000" stopOpacity={0} />
            <Stop offset="1" stopColor="#000000" stopOpacity={0.6} />
          </LinearGradient>
        </Defs>
        <Rect width="100%" height="100%" fill="url(#pair-scan-foot-fade)" />
      </Svg>
    </View>
  )
}
