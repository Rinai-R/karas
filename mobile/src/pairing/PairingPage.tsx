import { ChevronLeft, type LucideIcon } from 'lucide-react-native'
import type { ReactNode } from 'react'
import { KeyboardAvoidingView, Platform, ScrollView, Text, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { MotionPressable } from '../components/MotionPressable'
import { NavBar } from '../components/nav-bar/NavBar'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { MobileNativeChatBackdrop } from '../session/native-chat/MobileNativeChatBackdrop'
import { layout, radii, spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'

export function PairingPage(props: {
  title: string
  icon: LucideIcon
  heading: string
  message?: string
  onBack: () => void
  children: ReactNode
}) {
  const t = useMobileTranslation()
  const insets = useSafeAreaInsets()
  const styles = useThemedStyles(pairingStylesSheet)
  const colors = useMobileColors()
  const Icon = props.icon
  return (
    <KeyboardAvoidingView
      behavior={Platform.OS === 'ios' ? 'padding' : undefined}
      style={[styles.page, { paddingTop: insets.top }]}
    >
      <MobileNativeChatBackdrop />
      <NavBar
        title={props.title}
        leading={
          <MotionPressable
            accessibilityLabel={t('common.back', 'Back')}
            accessibilityRole="button"
            onPress={props.onBack}
            style={styles.back}
          >
            <ChevronLeft size={20} color={colors.textPrimary} />
          </MotionPressable>
        }
      />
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
    borderRadius: radii.pill,
    backgroundColor: colors.sheetGroup,
    alignItems: 'center',
    justifyContent: 'center'
  },
  content: {
    width: '100%',
    maxWidth: 560,
    alignSelf: 'center',
    paddingTop: 48,
    paddingHorizontal: layout.screenInset
  },
  hero: {
    width: 82,
    height: 82,
    borderRadius: 28,
    backgroundColor: colors.sheetGroup,
    alignSelf: 'center',
    alignItems: 'center',
    justifyContent: 'center',
    marginBottom: spacing.xl
  },
  heading: { ...type.pageTitle, fontSize: 23, textAlign: 'center', color: colors.textPrimary },
  message: {
    ...type.footnote,
    textAlign: 'center',
    color: colors.textSecondary,
    marginTop: spacing.md,
    marginBottom: spacing.xl
  },
  card: { backgroundColor: colors.sheetGroup, borderRadius: 20, paddingHorizontal: spacing.lg },
  label: { ...type.rowTitle, color: colors.textPrimary },
  field: { flex: 1, minHeight: 54, ...type.body, color: colors.textPrimary, textAlign: 'right' },
  fieldRow: { flexDirection: 'row', gap: spacing.md, alignItems: 'center' },
  separated: { borderTopWidth: 1, borderTopColor: colors.separator },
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
