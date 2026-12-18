import type { LucideIcon } from 'lucide-react-native'
import { Pressable, Text, View } from 'react-native'
import { MobileStateView } from '../../components/feedback/MobileStateView'
import { feedback, radii, spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'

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
  const Icon = props.icon
  const ActionIcon = props.action?.icon
  if (props.action) {
    return (
      <View
        style={[
          props.centred ? styles.centredBox : styles.topBox,
          props.bottomInset !== undefined && { paddingBottom: props.bottomInset }
        ]}
      >
        <Icon size={44} color={colors.textMuted} strokeWidth={1.6} />
        <Text style={styles.title}>{props.title}</Text>
        {props.message ? <Text style={styles.message}>{props.message}</Text> : null}
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={props.action.label}
          onPress={props.action.onPress}
          style={({ pressed }) => [styles.cta, pressed && styles.ctaPressed]}
        >
          {ActionIcon ? (
            <ActionIcon size={17} color={colors.onCreateActionFill} strokeWidth={2.2} />
          ) : null}
          <Text style={styles.ctaText}>{props.action.label}</Text>
        </Pressable>
      </View>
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
    flex: 1,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: spacing.xl
  },
  topBox: {
    marginTop: spacing.xxl,
    alignItems: 'center',
    paddingHorizontal: spacing.xl
  },
  title: {
    ...type.detailTitle,
    color: colors.textPrimary,
    textAlign: 'center',
    marginTop: spacing.md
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
    height: 44,
    paddingHorizontal: spacing.xl,
    borderRadius: radii.pill,
    backgroundColor: colors.createActionFill,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: spacing.xsm
  },
  ctaPressed: { opacity: feedback.pressedOpacity },
  ctaText: { ...type.button, color: colors.onCreateActionFill }
}))
