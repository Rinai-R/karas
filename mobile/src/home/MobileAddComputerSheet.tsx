import { useRouter } from 'expo-router'
import { ChevronRight, Globe, QrCode, Server, Wifi, X } from 'lucide-react-native'
import { useRef } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import { BottomDrawer } from '../components/bottom-drawer/BottomDrawer'
import { MotionPressable } from '../components/MotionPressable'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { radii, spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'

export function MobileAddComputerSheet(props: {
  visible: boolean
  onClose: () => void
  onScanCode: () => void
}) {
  const router = useRouter()
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  // Let the native sheet finish closing before the next screen asks for the camera.
  const next = useRef<(() => void) | null>(null)
  const options = [
    {
      method: 'code',
      icon: Globe,
      title: t('home.addComputer.remote', 'Remote pairing'),
      subtitle: t('home.addComputer.remoteHint', 'Use the pairing code from your computer')
    },
    {
      method: 'scan',
      icon: QrCode,
      title: t('home.addComputer.scanQr', 'Scan QR code'),
      subtitle: t(
        'home.addComputer.scanQrSubtitle',
        'Scan the code in Settings › Mobile on your computer'
      )
    },
    {
      method: 'direct',
      icon: Wifi,
      title: t('home.addComputer.directTitle', 'Direct connection'),
      subtitle: t('home.addComputer.directHint', 'Use a direct code on Wi-Fi or Tailscale')
    },
    {
      method: 'relay',
      icon: Server,
      title: t('home.addComputer.relayTitle', 'Connect via relay'),
      subtitle: t('home.addComputer.relayCheck', 'Verify the relay address in a pairing code')
    }
  ] as const
  return (
    <BottomDrawer
      visible={props.visible}
      onClose={props.onClose}
      onAfterClose={() => {
        const open = next.current
        next.current = null
        open?.()
      }}
    >
      <View style={styles.header}>
        <Text accessibilityRole="header" style={styles.heading}>
          {t('home.addComputer.title', 'Add computer')}
        </Text>
        <MotionPressable
          accessibilityRole="button"
          accessibilityLabel={t('common.close', 'Close')}
          hitSlop={7}
          style={styles.close}
          onPress={props.onClose}
        >
          <X size={17} color={colors.textPrimary} />
        </MotionPressable>
      </View>
      {options.map(({ method, title, subtitle, icon: Icon }, index) => (
        <MotionPressable
          key={method}
          accessibilityRole="button"
          style={styles.row}
          onPress={() => {
            if (next.current) {
              return
            }
            next.current =
              method === 'scan'
                ? props.onScanCode
                : () => router.push({ pathname: '/pair-scan', params: { method } })
            props.onClose()
          }}
        >
          <Icon size={20} strokeWidth={1.7} color={colors.textPrimary} />
          <View style={[styles.body, index > 0 && styles.separator]}>
            <View style={styles.copy}>
              <Text style={styles.title}>{title}</Text>
              <Text style={styles.subtitle}>{subtitle}</Text>
            </View>
            <ChevronRight size={15} color={colors.textMuted} />
          </View>
        </MotionPressable>
      ))}
    </BottomDrawer>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  header: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.md,
    paddingHorizontal: spacing.xsm,
    paddingBottom: spacing.lg,
    paddingTop: spacing.sm
  },
  heading: { ...type.detailTitle, flex: 1, color: colors.textPrimary },
  close: {
    width: 34,
    height: 34,
    borderRadius: radii.pill,
    backgroundColor: colors.iconWellFill,
    alignItems: 'center',
    justifyContent: 'center'
  },
  row: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.lg,
    paddingHorizontal: spacing.sm
  },
  body: {
    flex: 1,
    minHeight: 72,
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm,
    paddingVertical: spacing.md
  },
  copy: { flex: 1, gap: spacing.xs },
  separator: { borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: colors.separator },
  title: { ...type.rowTitle, fontWeight: '600', color: colors.textPrimary },
  subtitle: { ...type.meta, lineHeight: 19, color: colors.textSecondary }
}))
