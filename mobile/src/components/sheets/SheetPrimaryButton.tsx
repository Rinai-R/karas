import type { LucideIcon } from 'lucide-react-native'
import { feedback, radii, spacing, type } from '../../theme/mobile-theme'
import { MobilePendingButton } from '../controls/MobilePendingButton'
import { actionHighlight, themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'

type SheetPrimaryButtonProps = {
  label: string
  onPress: () => void
  disabled?: boolean
  busy?: boolean
  testID?: string
  /** Merge keeps desktop's merge green for the one action that lands a pull request. */
  tone?: 'default' | 'merge'
  size?: 'default' | 'compact'
  icon?: LucideIcon
  accessibilityLabel?: string
  accessibilityHint?: string
}

/** A sheet's full-width commit at its foot, e.g. "Create worktree". */
export function SheetPrimaryButton({
  label,
  onPress,
  disabled = false,
  busy = false,
  testID,
  tone = 'default',
  size = 'default',
  icon: Icon,
  accessibilityLabel,
  accessibilityHint
}: SheetPrimaryButtonProps) {
  const colors = useMobileColors()
  const sheetPrimaryButtonStyles = useThemedStyles(sheetPrimaryButtonStylesSheet)
  const foreground = tone === 'merge' ? colors.onMergeGreen : colors.onActionFill
  return (
    <MobilePendingButton
      label={label}
      icon={Icon ? <Icon size={17} color={foreground} strokeWidth={2.2} /> : undefined}
      style={[
        sheetPrimaryButtonStyles.button,
        tone === 'merge' ? sheetPrimaryButtonStyles.merge : actionHighlight,
        size === 'compact' && sheetPrimaryButtonStyles.compact
      ]}
      labelStyle={[
        sheetPrimaryButtonStyles.label,
        size === 'compact' && sheetPrimaryButtonStyles.compactLabel,
        { color: foreground }
      ]}
      spinnerColor={foreground}
      pending={busy}
      disabled={disabled}
      onPress={onPress}
      numberOfLines={0}
      testID={testID}
      accessibilityLabel={accessibilityLabel}
      accessibilityHint={accessibilityHint}
    />
  )
}

export const sheetPrimaryButtonStylesSheet = themedStyleSheet((colors) => ({
  button: {
    minHeight: 48,
    minWidth: 44,
    paddingVertical: spacing.sm,
    borderRadius: radii.surface,
    backgroundColor: colors.actionFill,
    flexDirection: 'row',
    gap: spacing.sm,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: spacing.lg
  },
  compact: { minHeight: 44, paddingHorizontal: spacing.md, borderRadius: radii.control },
  compactLabel: type.buttonCompact,
  merge: { backgroundColor: colors.mergeGreen },
  pressed: { opacity: feedback.pressedOpacity },
  label: { ...type.button, color: colors.onActionFill, flexShrink: 1, textAlign: 'center' }
}))
