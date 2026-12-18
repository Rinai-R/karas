import { Globe, QrCode, Server, Wifi } from 'lucide-react-native'
import { useState } from 'react'
import { Alert, Pressable, StyleSheet, Text, TextInput, View } from 'react-native'
import { BottomDrawer } from '../components/bottom-drawer/BottomDrawer'
import { IconTile, LIST_TILE_INSET } from '../components/icons/IconTile'
import { ListGroup, ListRow, SectionHeader } from '../components/list/ListGroup'
import { SheetHeader } from '../components/nav-bar/SheetHeader'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { feedback, radii, spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'

const DEFAULT_RELAY_URL = 'https://dsh.r2049.cn'

type AddStep = 'home' | 'relay' | 'direct'

function isHttpUrl(value: string): boolean {
  return /^https?:\/\/[^\s/]+/i.test(value.trim())
}

/** Add a computer in one sheet: relay service, QR scan, LAN direct address, or self-hosted relay. */
export function MobileAddComputerSheet(props: {
  visible: boolean
  onClose: () => void
  onScanCode: () => void
  onConnectDirect: (addressOrCode: string) => void
}) {
  const { visible, onClose, onScanCode, onConnectDirect } = props
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const [step, setStep] = useState<AddStep>('home')
  const [relayUrl, setRelayUrl] = useState(DEFAULT_RELAY_URL)
  const [relayCode, setRelayCode] = useState('')
  const [directInput, setDirectInput] = useState('')
  const [error, setError] = useState<string | null>(null)

  const handleClose = () => {
    setStep('home')
    setError(null)
    onClose()
  }

  const openRelay = (prefill: string) => {
    setRelayUrl(prefill)
    setError(null)
    setStep('relay')
  }

  const submitRelay = () => {
    const trimmedUrl = relayUrl.trim()
    if (!isHttpUrl(trimmedUrl)) {
      setError(t('home.addComputer.invalidRelayUrl', 'Enter a valid http:// or https:// URL.'))
      return
    }
    const trimmedCode = relayCode.trim()
    if (!trimmedCode) {
      setError(
        t('home.addComputer.missingPairingCode', 'Enter the pairing code from your computer.')
      )
      return
    }
    setError(null)
    Alert.alert(
      t('home.addComputer.relayPendingTitle', 'Relay transport not enabled yet'),
      t(
        'home.addComputer.relayPendingBody',
        'Relay {{url}} is configured. Enable the remote transport on your desktop to complete pairing.',
        { url: trimmedUrl }
      )
    )
  }

  const submitDirect = () => {
    const trimmed = directInput.trim()
    if (!trimmed) {
      setError(t('home.addComputer.missingDirectAddress', 'Enter an address or pairing link.'))
      return
    }
    setError(null)
    handleClose()
    onConnectDirect(trimmed)
  }

  return (
    <BottomDrawer visible={visible} onClose={handleClose}>
      <SheetHeader
        title={
          step === 'home'
            ? t('home.addComputer.title', 'Add computer')
            : step === 'relay'
              ? t('home.addComputer.relayTitle', 'Connect via relay')
              : t('home.addComputer.directTitle', 'Direct connection')
        }
        onBack={
          step === 'home'
            ? undefined
            : {
                label: t('common.back', 'Back'),
                onPress: () => {
                  setError(null)
                  setStep('home')
                }
              }
        }
        trailing={{ label: t('common.cancel', 'Cancel'), onPress: handleClose }}
      />

      {step === 'home' ? (
        <View style={styles.body}>
          <SectionHeader title={t('home.addComputer.relaySection', 'Remote relay')} first />
          <ListGroup separatorInset={LIST_TILE_INSET}>
            <ListRow
              title={t('home.addComputer.defaultRelay', 'Connect via relay')}
              subtitle={t(
                'home.addComputer.defaultRelaySubtitle',
                'End-to-end encrypted · LAN, P2P, TURN, or relay'
              )}
              leading={<IconTile icon={Globe} color={colors.tileBlue} />}
              navigates
              onPress={() => openRelay(DEFAULT_RELAY_URL)}
            />
          </ListGroup>

          <SectionHeader title={t('home.addComputer.otherWays', 'Other ways')} />
          <ListGroup separatorInset={LIST_TILE_INSET}>
            <ListRow
              title={t('home.addComputer.scanQr', 'Scan QR code')}
              subtitle={t(
                'home.addComputer.scanQrSubtitle',
                'Scan the code in Settings › Mobile on your computer'
              )}
              leading={<IconTile icon={QrCode} color={colors.tileIndigo} />}
              navigates
              onPress={() => {
                handleClose()
                onScanCode()
              }}
            />
            <ListRow
              title={t('home.addComputer.directLan', 'Direct LAN address')}
              subtitle={t(
                'home.addComputer.directLanSubtitle',
                'Connect on the same Wi-Fi or Tailscale'
              )}
              leading={<IconTile icon={Wifi} color={colors.tileGreen} />}
              navigates
              onPress={() => {
                setError(null)
                setStep('direct')
              }}
            />
            <ListRow
              title={t('home.addComputer.selfHostedRelay', 'Self-hosted relay')}
              subtitle={t(
                'home.addComputer.selfHostedRelaySubtitle',
                'Use your own relay server URL'
              )}
              leading={<IconTile icon={Server} color={colors.tileGray} />}
              navigates
              onPress={() => openRelay('')}
            />
          </ListGroup>
        </View>
      ) : step === 'relay' ? (
        <View style={styles.form}>
          <ListGroup>
            <View style={styles.fieldRow}>
              <Text style={styles.fieldLabel}>
                {t('home.addComputer.relayUrlLabel', 'Relay server')}
              </Text>
              <TextInput
                value={relayUrl}
                onChangeText={setRelayUrl}
                placeholder={DEFAULT_RELAY_URL}
                placeholderTextColor={colors.textMuted}
                autoCapitalize="none"
                autoCorrect={false}
                keyboardType="url"
                style={styles.fieldInput}
              />
            </View>
            <View style={styles.fieldRow}>
              <Text style={styles.fieldLabel}>
                {t('home.addComputer.pairingCodeLabel', 'Pairing code')}
              </Text>
              <TextInput
                value={relayCode}
                onChangeText={setRelayCode}
                placeholder={t(
                  'home.addComputer.pairingCodePlaceholder',
                  '8-character code from desktop'
                )}
                placeholderTextColor={colors.textMuted}
                autoCapitalize="none"
                autoCorrect={false}
                style={styles.fieldInput}
              />
            </View>
          </ListGroup>
          <Text style={styles.footer}>
            {t(
              'home.addComputer.relayHint',
              'Traffic is end-to-end encrypted. Relays cannot read your sessions.'
            )}
          </Text>
          {error ? <Text style={styles.error}>{error}</Text> : null}
          <Pressable
            accessibilityRole="button"
            onPress={submitRelay}
            style={({ pressed }) => [styles.submit, pressed && styles.submitPressed]}
          >
            <Text style={styles.submitText}>{t('home.addComputer.connect', 'Connect')}</Text>
          </Pressable>
        </View>
      ) : (
        <View style={styles.form}>
          <ListGroup>
            <View style={styles.fieldRow}>
              <Text style={styles.fieldLabel}>
                {t('home.addComputer.directAddressLabel', 'Address or pairing link')}
              </Text>
              <TextInput
                value={directInput}
                onChangeText={setDirectInput}
                placeholder={t(
                  'home.addComputer.directAddressPlaceholder',
                  'http://192.168.1.10:port or orca://pair?...'
                )}
                placeholderTextColor={colors.textMuted}
                autoCapitalize="none"
                autoCorrect={false}
                keyboardType="url"
                style={styles.fieldInput}
              />
            </View>
          </ListGroup>
          {error ? <Text style={styles.error}>{error}</Text> : null}
          <Pressable
            accessibilityRole="button"
            onPress={submitDirect}
            style={({ pressed }) => [styles.submit, pressed && styles.submitPressed]}
          >
            <Text style={styles.submitText}>{t('home.addComputer.connect', 'Connect')}</Text>
          </Pressable>
        </View>
      )}
    </BottomDrawer>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  body: { paddingBottom: spacing.lg },
  form: { gap: spacing.md, paddingTop: spacing.sm, paddingBottom: spacing.xl },
  fieldRow: {
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.sm,
    gap: spacing.xs
  },
  fieldLabel: { ...type.footnote, color: colors.textSecondary },
  fieldInput: {
    ...type.body,
    color: colors.textPrimary,
    paddingVertical: spacing.xs,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: 'transparent'
  },
  footer: {
    ...type.footnote,
    color: colors.textMuted,
    paddingHorizontal: spacing.lg
  },
  error: {
    ...type.footnote,
    color: colors.statusRed,
    paddingHorizontal: spacing.lg
  },
  submit: {
    height: 48,
    borderRadius: radii.pill,
    backgroundColor: colors.accentBlue,
    alignItems: 'center',
    justifyContent: 'center',
    marginTop: spacing.xs
  },
  submitPressed: { opacity: feedback.pressedOpacity },
  submitText: { ...type.button, color: colors.onAccent }
}))
