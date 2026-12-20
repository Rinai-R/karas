import type { ReactNode } from 'react'
import { Animated, StyleSheet, Text, View } from 'react-native'
import { NAV_BAR_HEIGHT, useNavBarScrollDivider } from '../../components/nav-bar/NavBar'
import { NavBarButtonOnSheetContext } from '../../components/nav-bar/NavBarButton'
import { spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import { MobileHomeTabComputerLine, type HomeTabComputer } from './MobileHomeTabComputer'

export type MobileHomeTabTitleState = ReturnType<typeof useMobileHomeTabTitle>

/** Scroll-only hairline state shared by a Home tab's header and its scrollable list. */
export function useMobileHomeTabTitle() {
  return useNavBarScrollDivider()
}

/** Keep the title and trailing controls aligned as the status line changes. */
export function MobileHomeTabHeader(props: {
  title: string
  tabTitle: MobileHomeTabTitleState
  /** The page's own title size, for the tab Home opens on. */
  large?: boolean
  /** At most two NavBarButtons. */
  trailing?: ReactNode
  computer?: HomeTabComputer | null
  /** A line under the title in place of the computer's. */
  subtitle?: ReactNode
}) {
  const styles = useThemedStyles(stylesSheet)
  return (
    <NavBarButtonOnSheetContext value={true}>
      <View style={styles.chrome}>
        <View style={styles.row}>
          <Text
            style={[styles.title, props.large && styles.titleLarge]}
            numberOfLines={1}
            accessibilityRole="header"
          >
            {props.title}
          </Text>
          {props.trailing ? <View style={styles.trailing}>{props.trailing}</View> : null}
        </View>
        {props.computer ? (
          <View style={styles.subtitleRow}>
            <MobileHomeTabComputerLine computer={props.computer} />
          </View>
        ) : props.subtitle ? (
          <View style={styles.subtitleRow}>{props.subtitle}</View>
        ) : null}
        <Animated.View
          pointerEvents="none"
          style={[styles.divider, { opacity: props.tabTitle.dividerOpacity }]}
        />
      </View>
    </NavBarButtonOnSheetContext>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  chrome: {
    backgroundColor: 'transparent',
    paddingTop: spacing.md,
    paddingHorizontal: spacing.lgx,
    paddingBottom: spacing.md
  },
  row: {
    minHeight: NAV_BAR_HEIGHT,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: spacing.sm
  },
  title: {
    ...type.homeTabTitle,
    color: colors.textPrimary,
    flex: 1,
    minWidth: 0
  },
  titleLarge: {
    fontSize: 29,
    lineHeight: 37,
    fontWeight: '700',
    letterSpacing: -0.7
  },
  trailing: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm,
    flexShrink: 0
  },
  subtitleRow: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 5,
    minWidth: 0,
    marginTop: spacing.sm,
    minHeight: 22
  },
  divider: {
    position: 'absolute',
    left: spacing.lgx,
    right: spacing.lgx,
    bottom: 0,
    height: StyleSheet.hairlineWidth,
    backgroundColor: colors.borderSubtle
  }
}))
