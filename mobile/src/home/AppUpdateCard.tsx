import { ArrowUpFromLine, X } from 'lucide-react-native'
import { Pressable, StyleSheet, Text, View } from 'react-native'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { radii, spacing } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useLargeSystemText } from '../theme/use-large-system-text'
import { useMobileColors } from '../theme/use-mobile-color-scheme'

export function AppUpdateCard(props: {
  version: string
  onPress: () => void
  onDismiss: () => void
}) {
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const largeText = useLargeSystemText()
  const title = t('home.appUpdateCard.title', 'Karas {{version}} is available', {
    version: props.version
  })
  return (
    <View style={styles.card}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t(
          'home.appUpdateCard.updateAccessibilityLabel',
          'Karas {{version}} is available, tap to update',
          { version: props.version }
        )}
        style={({ pressed }) => [styles.cardMain, pressed && styles.cardPressed]}
        onPress={props.onPress}
      >
        <ArrowUpFromLine size={19} color={colors.actionText} />
        <View style={[styles.copy, largeText && styles.stacked]}>
          <Text style={[styles.title, !largeText && styles.inlineTitle]}>{title}</Text>
          <Text style={[styles.updateLabel, !largeText && styles.inlineAction]}>
            {t('home.appUpdateCard.update', 'Update')}
          </Text>
        </View>
      </Pressable>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t(
          'home.appUpdateCard.dismissAccessibilityLabel',
          'Dismiss Karas {{version}} update',
          { version: props.version }
        )}
        style={({ pressed }) => [styles.dismissButton, pressed && styles.dismissPressed]}
        onPress={props.onDismiss}
      >
        <X size={17} color={colors.textMuted} />
      </Pressable>
    </View>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  card: {
    flexDirection: 'row',
    alignItems: 'center',
    marginTop: spacing.lg,
    borderRadius: radii.surface,
    borderColor: colors.borderSubtle,
    borderWidth: StyleSheet.hairlineWidth,
    backgroundColor: colors.sheetGroup,
    overflow: 'hidden'
  },
  cardMain: {
    flex: 1,
    minWidth: 0,
    flexDirection: 'row',
    alignItems: 'center',
    minHeight: 52,
    gap: spacing.sm,
    paddingLeft: spacing.md,
    paddingVertical: spacing.sm
  },
  cardPressed: { backgroundColor: colors.translucentFill },
  copy: { flex: 1, flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  stacked: { flexDirection: 'column', alignItems: 'flex-start' },
  title: { color: colors.textPrimary, fontSize: 15, fontWeight: '500' },
  inlineTitle: { flex: 1 },
  inlineAction: { maxWidth: '40%' },
  updateLabel: { color: colors.actionText, fontSize: 14, fontWeight: '600' },
  dismissButton: {
    width: 44,
    minHeight: 44,
    alignSelf: 'stretch',
    alignItems: 'center',
    justifyContent: 'center'
  },
  dismissPressed: { backgroundColor: colors.translucentFill }
}))
