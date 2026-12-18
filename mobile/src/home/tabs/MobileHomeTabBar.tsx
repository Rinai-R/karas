import { Platform, StyleSheet, View, type HostInstance } from 'react-native'
import type { BotTabIcon } from '../../../../src/shared/bots/bot-tab-icons'
import { useEffect, useState, type ComponentType, type RefObject } from 'react'
import Animated, {
  ReduceMotion,
  useAnimatedStyle,
  useSharedValue,
  withTiming
} from 'react-native-reanimated'
import { MotionPressable } from '../../components/MotionPressable'
import { cssTransition, MotionView } from '../../components/motion/css-transition'
import { GlassSurface } from '../../components/glass/GlassSurface'
import { NavBarBadge } from '../../components/nav-bar/NavBarButton'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useReduceMotion } from '../../platform/accessibility/use-reduced-motion'
import { radii, spacing } from '../../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { HOME_TAB_ICONS, type HomeTabIconProps } from './home-tab-icons'
import { HOME_EASE_OUT, type HomeTabId } from './home-tabs'

// The pill's height: a 44 pt tab and its padding; the round key beside it matches.
const BAR_HEIGHT = 56
const BAR_PADDING = (BAR_HEIGHT - 44) / 2

/** Home's tabs, a glass pill floating over the page above the home indicator. */
export function MobileHomeTabBar(props: {
  /** The page under the bar, which its glass shows through. */
  glassTarget: RefObject<HostInstance | null>
  tabs: readonly HomeTabId[]
  active: HomeTabId
  /** Bots' Needs you items; shown on Bots. */
  botsBadge: number
  botIcon?: BotTabIcon
  onSelect: (tab: HomeTabId) => void
}) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(stylesSheet)
  const labels: Record<HomeTabId, string> = {
    bots: t('home.tabs.bots', 'Bots'),
    computers: t('home.tabs.computers', 'Computers'),
    automations: t('home.tabs.automations', 'Automations'),
    settings: t('common.settings', 'Settings')
  }
  const badges: Partial<Record<HomeTabId, number>> = { bots: props.botsBadge }
  const reduced = useReduceMotion()
  const activeIndex = props.tabs.indexOf(props.active)
  return (
    <GlassSurface
      target={props.glassTarget}
      radius={BAR_HEIGHT / 2}
      style={[styles.floating, styles.bar]}
      // Android has no 'tabbar' role and crashes on mount; iOS keeps its tab-bar trait.
      accessibilityRole={Platform.OS === 'ios' ? 'tabbar' : 'tablist'}
    >
      <View pointerEvents="none" style={styles.track}>
        <MotionView
          style={[
            styles.selection,
            {
              width: `${100 / props.tabs.length}%`,
              transform: [{ translateX: `${activeIndex * 100}%` }],
              ...cssTransition(['transform'], reduced ? 0 : 200, [0.77, 0, 0.175, 1])
            }
          ]}
        />
      </View>
      {props.tabs.map((tab) => (
        <TabButton
          key={tab}
          icon={HOME_TAB_ICONS[tab]}
          botIcon={tab === 'bots' ? (props.botIcon ?? 'default') : undefined}
          label={labels[tab]}
          selected={tab === props.active}
          badge={badges[tab] ?? 0}
          onPress={() => props.onSelect(tab)}
        />
      ))}
    </GlassSurface>
  )
}

/** A round key of the same glass, floating beside the tab bar. */
export function MobileHomeTabBarKey(props: {
  glassTarget: RefObject<HostInstance | null>
  icon: ComponentType<{ size?: number; color?: string; strokeWidth?: number }>
  accessibilityLabel: string
  onPress: () => void
}) {
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const Icon = props.icon
  return (
    <MotionPressable
      accessibilityRole="button"
      accessibilityLabel={props.accessibilityLabel}
      onPress={props.onPress}
    >
      <GlassSurface
        target={props.glassTarget}
        radius={BAR_HEIGHT / 2}
        style={[styles.floating, styles.key]}
      >
        <Icon size={22} color={colors.textPrimary} strokeWidth={2} />
      </GlassSurface>
    </MotionPressable>
  )
}

function TabButton(props: {
  icon: (props: HomeTabIconProps) => React.JSX.Element
  botIcon?: BotTabIcon
  label: string
  selected: boolean
  badge: number
  onPress: () => void
}) {
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const Icon = props.icon
  const tint = props.selected ? colors.textPrimary : colors.textMuted
  return (
    <MotionPressable
      accessibilityRole="tab"
      accessibilityLabel={props.badge > 0 ? `${props.label}, ${props.badge}` : props.label}
      accessibilityState={{ selected: props.selected }}
      onPress={props.onPress}
      style={styles.tab}
    >
      <View style={styles.icon}>
        <Icon
          size={props.botIcon ? 24 : 22}
          color={tint}
          active={props.selected}
          botIcon={props.botIcon}
        />
        <TabBadge count={props.badge} />
      </View>
    </MotionPressable>
  )
}

const BADGE_IN_MS = 150
const BADGE_OUT_MS = 120
const BADGE_FROM_SCALE = 0.9

/**
 * Needs-you count on a tab: it fades in growing from 0.9, fades out when the count reaches 0, and
 * stays still while the count changes. Shared values, not layout animations: the tab bar hides with
 * display none under the keyboard, which a layout animation would read as an unmount and a remount.
 */
function TabBadge({ count }: { count: number }) {
  const styles = useThemedStyles(stylesSheet)
  const colors = useMobileColors()
  // Reduce Motion keeps the fade and drops the growth.
  const reduceMotion = useReduceMotion()
  const shown = count > 0
  // The count it fades out with once it reaches 0.
  const [lastCount, setLastCount] = useState(count)
  if (shown && count !== lastCount) {
    setLastCount(count)
  }
  const progress = useSharedValue(0)
  useEffect(() => {
    progress.set(
      withTiming(shown ? 1 : 0, {
        duration: shown ? BADGE_IN_MS : BADGE_OUT_MS,
        easing: HOME_EASE_OUT,
        reduceMotion: ReduceMotion.Never
      })
    )
  }, [progress, shown])
  const style = useAnimatedStyle(() => ({
    opacity: progress.get(),
    transform: [
      { scale: reduceMotion ? 1 : BADGE_FROM_SCALE + (1 - BADGE_FROM_SCALE) * progress.get() }
    ]
  }))
  return (
    <Animated.View style={[styles.badgeAnchor, style]} pointerEvents="none">
      <NavBarBadge
        count={shown ? count : lastCount}
        color={colors.agentQuestion}
        ringColor={colors.bgPanel}
        style={styles.badge}
      />
    </Animated.View>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  track: { position: 'absolute', left: BAR_PADDING, right: BAR_PADDING, top: BAR_PADDING },
  selection: {
    height: 44,
    borderRadius: 22,
    backgroundColor: colors.tabActiveFill,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.borderSubtle
  },
  // The glass draws the fill and the edge.
  floating: { height: BAR_HEIGHT, borderRadius: radii.pill },
  bar: {
    flex: 1,
    flexDirection: 'row',
    alignItems: 'center',
    padding: BAR_PADDING
  },
  key: { width: BAR_HEIGHT, alignItems: 'center', justifyContent: 'center' },
  tab: {
    flex: 1,
    height: 44,
    borderRadius: (BAR_HEIGHT - BAR_PADDING * 2) / 2,
    alignItems: 'center',
    justifyContent: 'center'
  },
  icon: { width: 28, height: 24, alignItems: 'center', justifyContent: 'center' },
  // Over the glyph's top-right shoulder, with room past the 30 pt icon box so "99+" never wraps.
  badgeAnchor: {
    position: 'absolute',
    top: -spacing.xs,
    left: 20,
    right: -36,
    alignItems: 'flex-start'
  },
  badge: { position: 'relative', top: 0, right: 0 }
}))
