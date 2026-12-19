import { Check, Copy, Laptop } from 'lucide-react-native'
import { useEffect, useState } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import { MotionPressable } from '../components/MotionPressable'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useClipboardWriter } from '../platform/clipboard/clipboard'
import { triggerError } from '../platform/haptics/haptics'
import { spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { PairingPage, pairingStylesSheet } from './PairingPage'

export function PairVerification({
  code,
  server,
  onBack
}: {
  code: string
  server: string
  onBack: () => void
}) {
  const t = useMobileTranslation()
  const page = useThemedStyles(pairingStylesSheet)
  const styles = useThemedStyles(stylesSheet)
  const clipboard = useClipboardWriter()
  const [state, setState] = useState<'idle' | 'copying' | 'copied' | 'failed'>('idle')
  const copied = state === 'copied'
  const label = copied ? t('common.copied', 'Copied') : t('common.copy', 'Copy')
  const Icon = copied ? Check : Copy

  useEffect(() => {
    if (!copied) {
      return
    }
    const timer = setTimeout(() => setState('idle'), 2000)
    return () => clearTimeout(timer)
  }, [copied])

  async function copy() {
    setState('copying')
    try {
      await clipboard.writeText(code)
      setState('copied')
    } catch {
      triggerError()
      setState('failed')
    }
  }

  return (
    <PairingPage
      title={t('app.pairConfirm.title', 'Confirm pairing')}
      icon={Laptop}
      heading={t('app.pairConfirm.verifyRemote', 'Enter this code on your computer')}
      onBack={onBack}
    >
      <View style={[page.card, page.actions, styles.codeCard]}>
        <Text
          selectable
          numberOfLines={1}
          adjustsFontSizeToFit
          accessibilityLiveRegion="polite"
          accessibilityLabel={code.split('').join(' ')}
          style={styles.code}
        >
          {code}
        </Text>
        <MotionPressable
          accessibilityRole="button"
          accessibilityLabel={label}
          accessibilityLiveRegion="polite"
          disabled={state === 'copying'}
          onPress={() => void copy()}
          style={[page.button, styles.copy]}
        >
          <Icon size={17} color={page.buttonText.color} />
          <Text style={page.buttonText}>{label}</Text>
        </MotionPressable>
        {state === 'failed' ? (
          <Text accessibilityRole="alert" style={page.hint}>
            {t('components.sourceCopyButton.couldNotCopy', "Couldn't copy")}
          </Text>
        ) : null}
      </View>
      <View style={page.identity}>
        <Text style={page.hint}>{t('app.pairConfirm.remoteServer', 'Remote access server')}</Text>
        <Text style={page.endpoint}>{server}</Text>
      </View>
    </PairingPage>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  codeCard: {
    paddingVertical: spacing.lgx,
    backgroundColor: colors.glassVeil,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.floatingCardBorder
  },
  code: {
    ...type.pageTitle,
    fontFamily: type.code.fontFamily,
    letterSpacing: spacing.xs,
    color: colors.textPrimary,
    textAlign: 'center',
    writingDirection: 'ltr',
    marginVertical: spacing.md
  },
  copy: {
    flexDirection: 'row',
    alignSelf: 'center',
    minWidth: 120,
    minHeight: 44,
    paddingHorizontal: spacing.xl,
    backgroundColor: colors.translucentFill,
    gap: spacing.sm
  }
}))
