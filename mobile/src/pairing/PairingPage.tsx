import { ChevronLeft, type LucideIcon } from 'lucide-react-native'
import { useRef, type ReactNode } from 'react'
import {
  KeyboardAvoidingView,
  Platform,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type HostInstance
} from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { GlassTarget } from '../../modules/karas-glass/src'
import { GlassSurface } from '../components/glass/GlassSurface'
import { MotionPressable } from '../components/MotionPressable'
import { NavBar } from '../components/nav-bar/NavBar'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { MobileNativeChatBackdrop } from '../session/native-chat/MobileNativeChatBackdrop'
import { radii, spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'

export function PairingHeader({ title, onBack }: { title?: string; onBack: () => void }) {
  const t = useMobileTranslation()
  const target = useRef<HostInstance>(null)
  const styles = useThemedStyles(pairingStylesSheet)
  const colors = useMobileColors()
  return (
    <>
      <GlassTarget ref={target} pointerEvents="none" style={StyleSheet.absoluteFill}>
        <MobileNativeChatBackdrop />
      </GlassTarget>
      <NavBar
        title={title}
        actionFrameSize={44}
        actionCount={1}
        actionInset={18}
        leading={
          <MotionPressable
            accessibilityLabel={t('common.back', 'Back')}
            accessibilityRole="button"
            hitSlop={2}
            onPress={onBack}
          >
            <GlassSurface target={target} radius={22} style={styles.back}>
              <ChevronLeft size={22} strokeWidth={1.8} color={colors.textPrimary} />
            </GlassSurface>
          </MotionPressable>
        }
      />
    </>
  )
}

export function PairingPage(props: {
  title: string
  icon: LucideIcon
  heading: string
  message?: string
  onBack: () => void
  children: ReactNode
}) {
  const insets = useSafeAreaInsets()
  const styles = useThemedStyles(pairingStylesSheet)
  const colors = useMobileColors()
  const Icon = props.icon
  return (
    <KeyboardAvoidingView
      behavior={Platform.OS === 'ios' ? 'padding' : undefined}
      style={[styles.page, { paddingTop: insets.top }]}
    >
      <PairingHeader title={props.title} onBack={props.onBack} />
      <ScrollView
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + spacing.xl }]}
      >
        <View style={styles.hero}>
          <Icon color={colors.textPrimary} size={34} strokeWidth={1.65} />
        </View>
        <Text style={styles.heading} accessibilityRole="header">
          {props.heading}
        </Text>
        {props.message ? <Text style={styles.message}>{props.message}</Text> : null}
        {props.children}
      </ScrollView>
    </KeyboardAvoidingView>
  )
}

export const pairingStylesSheet = themedStyleSheet((colors) => ({
  page: { flex: 1, backgroundColor: colors.groupedPage },
  back: {
    width: 44,
    height: 44,
    alignItems: 'center',
    justifyContent: 'center'
  },
  content: {
    width: '100%',
    maxWidth: 560,
    alignSelf: 'center',
    paddingTop: 48,
    paddingHorizontal: spacing.lgx
  },
  hero: {
    width: 82,
    height: 82,
    borderRadius: 28,
    backgroundColor: colors.glassVeil,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.cardTopRim,
    alignSelf: 'center',
    alignItems: 'center',
    justifyContent: 'center',
    marginBottom: spacing.xl
  },
  heading: { ...type.pageTitle, fontSize: 23, textAlign: 'center', color: colors.textPrimary },
  message: {
    ...type.rowSubtitle,
    lineHeight: 21,
    paddingHorizontal: spacing.md,
    textAlign: 'center',
    color: colors.textSecondary,
    marginTop: spacing.md,
    marginBottom: spacing.xl
  },
  card: {
    backgroundColor: colors.sheetGroup,
    borderRadius: 20,
    paddingHorizontal: spacing.lg,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.borderSubtle
  },
  label: { ...type.rowTitle, maxWidth: '45%', fontWeight: '500', color: colors.textPrimary },
  field: { flex: 1, minHeight: 54, ...type.body, color: colors.textPrimary, textAlign: 'right' },
  fieldRow: { flexDirection: 'row', gap: spacing.md, alignItems: 'center' },
  separated: { borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: colors.separator },
  identity: { paddingVertical: spacing.lg, gap: spacing.xsm, alignItems: 'center' },
  hint: { ...type.meta, color: colors.textSecondary, textAlign: 'center' },
  endpoint: {
    ...type.body,
    color: colors.textPrimary,
    textAlign: 'center',
    writingDirection: 'ltr'
  },
  fingerprint: {
    ...type.code,
    fontSize: 20,
    lineHeight: 28,
    fontWeight: '600',
    textAlign: 'center',
    writingDirection: 'ltr',
    color: colors.textPrimary
  },
  error: { ...type.footnote, marginTop: spacing.md, color: colors.statusRed },
  actions: { gap: spacing.md, marginTop: spacing.xl },
  button: {
    minHeight: 48,
    borderRadius: radii.pill,
    paddingVertical: spacing.md,
    paddingHorizontal: spacing.lg,
    backgroundColor: colors.iconWellFill,
    alignItems: 'center',
    justifyContent: 'center'
  },
  primary: { backgroundColor: colors.createActionFill },
  buttonText: { ...type.button, color: colors.textPrimary, textAlign: 'center' },
  primaryText: { ...type.button, color: colors.onCreateActionFill, textAlign: 'center' }
}))
