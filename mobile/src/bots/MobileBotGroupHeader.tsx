import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { ChevronLeft, UsersRound } from 'lucide-react-native'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import { NavBar } from '../components/nav-bar/NavBar'
import { MotionPressable } from '../components/MotionPressable'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { radii, spacing } from '../theme/mobile-theme'

const headerStyles = themedStyleSheet((colors) => ({
  round: {
    width: 44,
    height: 44,
    alignItems: 'center',
    justifyContent: 'center',
    borderRadius: radii.pill,
    backgroundColor: colors.glassVeil,
    boxShadow: '0px 4px 14px rgba(11, 21, 45, 0.07)'
  }
}))
export function MobileBotGroupHeader({
  name,
  members,
  workers,
  workingCount,
  onBack,
  onMenu
}: {
  name?: string
  members: number
  workers: number
  workingCount: number
  onBack: () => void
  onMenu: () => void
}) {
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const header = useThemedStyles(headerStyles)
  return (
    <NavBar
      actionFrameSize={44}
      actionCount={1}
      actionInset={spacing.lg}
      leading={
        <MotionPressable
          style={header.round}
          accessibilityRole="button"
          accessibilityLabel={t('bots.groups.back', 'Back')}
          onPress={onBack}
        >
          <ChevronLeft size={21} color={colors.textPrimary} />
        </MotionPressable>
      }
      title={name ?? t('bots.groups.group', 'Group')}
      subtitle={[
        members > 0 ? t('bots.groups.memberCount', '{{count}} bots', { count: members }) : null,
        workers > 0
          ? t('bots.workspace.workerCount', '{{count}} workers', {
              count: workers,
              defaultValue_one: '{{count}} worker'
            })
          : workingCount > 0
            ? t('bots.groups.workingCount', '{{count}} working', { count: workingCount })
            : null
      ]
        .filter(Boolean)
        .join(' · ')}
      trailing={
        <MotionPressable
          style={header.round}
          accessibilityRole="button"
          accessibilityLabel={t('bots.groups.groupActions', 'Group actions')}
          onPress={onMenu}
        >
          <UsersRound size={21} color={colors.textPrimary} />
        </MotionPressable>
      }
    />
  )
}
