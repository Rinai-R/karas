import type { LucideIcon } from 'lucide-react-native'
import { ScrollView, StyleSheet, Text, View } from 'react-native'
import { MotionPressable } from '../../components/MotionPressable'
import { MobileStateView } from '../../components/feedback/MobileStateView'
import { feedback, radii, spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import { useMobileColorScheme, useMobileColors } from '../../theme/use-mobile-color-scheme'

export type HomeTabEmptyAction = {
  label: string
  icon?: LucideIcon
  onPress: () => void
}

/** A Home tab with nothing to list: centred icon, title, copy, and an inline accent primary action. */
export function MobileHomeTabEmpty(props: {
  icon: LucideIcon
  title: string
  message?: string
  /** Primary action placed right below the copy. */
  action?: HomeTabEmptyAction
  bottomInset?: number
  /** Centres in the space it is given, for a tab with nothing else on it. */
  centred?: boolean
}) {
  const styles = useThemedStyles(stylesSheet)
  const colors = useMobileColors()
  const scheme = useMobileColorScheme()
  const Icon = props.icon
  const ActionIcon = props.action?.icon
  const medallionShadow = scheme === 'dark' ? styles.shadowDark : styles.shadowLight
  if (props.action) {
    return (
      <ScrollView
        showsVerticalScrollIndicator={false}
        contentContainerStyle={[
          props.centred ? styles.centredBox : styles.topBox,
          props.bottomInset !== undefined && { paddingBottom: props.bottomInset }
        ]}
      >
        <View style={[styles.medallion, medallionShadow]}>
          <View pointerEvents="none" style={styles.medallionRim} />
          <Icon size={28} color={colors.textPrimary} strokeWidth={1.6} />
        </View>
        <Text style={styles.title}>{props.title}</Text>
        {props.message ? <Text style={styles.message}>{props.message}</Text> : null}
        <MotionPressable
          accessibilityRole="button"
          accessibilityLabel={props.action.label}
          onPress={props.action.onPress}
          style={({ pressed }) => [styles.cta, medallionShadow, pressed && styles.ctaPressed]}
        >
          {ActionIcon ? (
            <ActionIcon size={17} color={colors.onCreateActionFill} strokeWidth={2.2} />
          ) : null}
          <Text style={styles.ctaText}>{props.action.label}</Text>
        </MotionPressable>
      </ScrollView>
    )
  }
  return (
    <View style={props.centred ? styles.centred : styles.top}>
      <MobileStateView
        icon={props.icon}
        title={props.title}
        message={props.message}
        bottomInset={props.bottomInset}
      />
    </View>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  centred: { flex: 1 },
  top: { marginTop: spacing.xxl },
  centredBox: {
    flexGrow: 1,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: spacing.lg,
    paddingTop: spacing.lg
  },
  topBox: {
    marginTop: spacing.xxl,
    alignItems: 'center',
    paddingHorizontal: spacing.xl
  },
  medallion: {
    width: 64,
    height: 64,
    borderRadius: 20,
    backgroundColor: colors.glassVeil,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.borderSubtle,
    alignItems: 'center',
    justifyContent: 'center',
    overflow: 'hidden'
  },
  medallionRim: {
    position: 'absolute',
    top: 0,
    left: 0,
    right: 0,
    height: 1,
    backgroundColor: colors.cardTopRim
  },
  shadowLight: {
    boxShadow: '0px 6px 18px rgba(15, 28, 56, 0.08)'
  },
  shadowDark: {
    boxShadow: '0px 8px 24px rgba(3, 6, 14, 0.42)'
  },
  title: {
    ...type.detailTitle,
    color: colors.textPrimary,
    textAlign: 'center',
    marginTop: spacing.lg
  },
  message: {
    ...type.rowSubtitle,
    color: colors.textSecondary,
    textAlign: 'center',
    marginTop: spacing.xsm,
    maxWidth: 280
  },
  cta: {
    marginTop: spacing.lgx,
    minHeight: 48,
    paddingVertical: spacing.md,
    paddingHorizontal: spacing.xl,
    borderRadius: radii.pill,
    backgroundColor: colors.createActionFill,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: spacing.xsm
  },
  ctaPressed: { opacity: feedback.pressedOpacity },
  ctaText: { ...type.button, color: colors.onCreateActionFill, flexShrink: 1, textAlign: 'center' }
}))
