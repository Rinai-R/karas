import { Laptop, Server, Wifi } from 'lucide-react-native'
import { useState } from 'react'
import { Text, TextInput, View } from 'react-native'
import type { PairingOffer } from '../../../src/shared/remote-runtime/pairing/mobile-relay-pairing-offer'
import {
  PAIRING_INPUT_MAX_CHARACTERS,
  PAIRING_RELAY_URL_MAX_CHARACTERS
} from '../../../src/shared/remote-runtime/pairing/mobile-pairing-protocol-limits'
import { MotionPressable } from '../components/MotionPressable'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import { parsePairingCode } from './pairing'
import { PairingPage, pairingStylesSheet } from './PairingPage'

export type PairCodeMethod = 'code' | 'direct' | 'relay'

export function PairCodeEntry(props: {
  method: PairCodeMethod
  onBack: () => void
  onOffer: (offer: PairingOffer) => void
}) {
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(pairingStylesSheet)
  const [code, setCode] = useState('')
  const [director, setDirector] = useState('')
  const [error, setError] = useState<string | null>(null)
  const direct = props.method === 'direct'
  const relay = props.method === 'relay'
  const incomplete = !code.trim() || (relay && !director.trim())
  const label = t('home.addComputer.pairingCodeLabel', 'Pairing code')
  const relayLabel = t('home.addComputer.relayUrlLabel', 'Relay server')

  function submit() {
    if (incomplete) {
      return
    }
    const offer = parsePairingCode(code)
    if (!offer) {
      setError(
        t(
          'app.pairScan.invalidPairingCode',
          'Not a valid pairing code — copy it from your computer and paste again'
        )
      )
      return
    }
    // Never rewrite an offer's endpoint or strip its relay credentials to force a path.
    if (direct && (offer.relay || offer.remote)) {
      setError(
        t(
          'home.addComputer.directOnly',
          'This code includes a relay. Use Remote pairing or copy a direct-only code.'
        )
      )
      return
    }
    const server = offer.remote?.server ?? offer.relay?.directorUrl
    if (relay && (!server || director.trim().replace(/\/$/, '') !== server)) {
      setError(
        t(
          'home.addComputer.relayMismatch',
          'Use a code for this relay and enter its exact HTTPS address.'
        )
      )
      return
    }
    props.onOffer(offer)
  }

  return (
    <PairingPage
      title={
        direct
          ? t('home.addComputer.directTitle', 'Direct connection')
          : relay
            ? t('home.addComputer.relayTitle', 'Connect via relay')
            : t('home.addComputer.remote', 'Remote pairing')
      }
      icon={direct ? Wifi : relay ? Server : Laptop}
      heading={t('home.addComputer.enterCode', 'Enter pairing code')}
      message={
        direct
          ? t(
              'home.addComputer.directInstructions',
              'Connect to the same Wi-Fi or Tailscale network and paste a direct-only pairing code from your computer.'
            )
          : relay
            ? t(
                'home.addComputer.relayInstructions',
                'Enter your relay’s HTTPS address and paste the pairing code from your computer. The address must match the code.'
              )
            : t(
                'home.addComputer.instructions',
                'Open Settings → Mobile on your computer and copy the code under the pairing QR code.'
              )
      }
      onBack={props.onBack}
    >
      <View style={styles.fields}>
        {relay ? (
          <View style={styles.fieldRow}>
            <Text style={styles.label}>{relayLabel}</Text>
            <TextInput
              accessibilityLabel={relayLabel}
              placeholder={t('home.addComputer.relayUrlHint', 'HTTPS address')}
              placeholderTextColor={colors.textMuted}
              style={styles.field}
              autoCapitalize="none"
              autoCorrect={false}
              keyboardType="url"
              maxLength={PAIRING_RELAY_URL_MAX_CHARACTERS + 1}
              value={director}
              onChangeText={(value) => {
                setError(null)
                setDirector(value)
              }}
            />
          </View>
        ) : null}
        <View style={styles.fieldRow}>
          <Text style={styles.label}>{label}</Text>
          <TextInput
            accessibilityLabel={label}
            placeholder={t('app.pairScan.pasteCode', 'Paste code')}
            placeholderTextColor={colors.textMuted}
            style={[styles.field, code.length > 0 && styles.maskedCode]}
            value={code}
            onChangeText={(value) => {
              setError(null)
              setCode(value)
            }}
            onSubmitEditing={submit}
            secureTextEntry
            autoComplete="off"
            importantForAutofill="no"
            autoCapitalize="none"
            autoCorrect={false}
            spellCheck={false}
            maxLength={PAIRING_INPUT_MAX_CHARACTERS + 1}
            returnKeyType="next"
          />
        </View>
      </View>
      {error ? (
        <Text accessibilityRole="alert" style={styles.error}>
          {error}
        </Text>
      ) : null}
      <View style={styles.nextAction}>
        <MotionPressable
          accessibilityRole="button"
          disabled={incomplete}
          accessibilityState={{ disabled: incomplete }}
          style={[styles.button, incomplete ? styles.inactive : styles.primary]}
          onPress={submit}
        >
          <Text style={incomplete ? styles.inactiveText : styles.primaryText}>
            {t('home.addComputer.next', 'Next')}
          </Text>
        </MotionPressable>
      </View>
    </PairingPage>
  )
}
