import { memo } from 'react'
import { Text, View } from 'react-native'
import { ShieldCheck } from 'lucide-react-native'
import { MotionPressable } from '../../components/MotionPressable'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { BOT_ITEMS_OPEN_PANE_KEY } from '../../bots/bot-items-page-host'
import { terminalNeedsYou } from '../../bots/bot-home-status'
import { spacing } from '../../theme/mobile-theme'
import { useThemedStyles } from '../../theme/themed-styles'
import { homeListStylesSheet } from '../home-list-styles'
import type { HomeBotRow } from './home-bot-rows'

/** Home's Needs you group: one row per bot waiting on you, saying what waits; a bot's opens its Items. */
export const MobileHomeNeedsYouRows = memo(function MobileHomeNeedsYouRows(props: {
  rows: readonly HomeBotRow[]
  onOpen: (row: HomeBotRow, paneKey?: string) => void
}) {
  const list = useThemedStyles(homeListStylesSheet)
  const colors = useMobileColors()
  return props.rows.map((row) => (
    <MotionPressable
      rowFill={colors.translucentFill}
      key={row.key}
      accessibilityRole="button"
      accessibilityLabel={[row.title, row.preview].filter(Boolean).join(', ')}
      onPress={() =>
        row.kind === 'bot' && !terminalNeedsYou(row.bot.homeState)
          ? props.onOpen(row, BOT_ITEMS_OPEN_PANE_KEY)
          : props.onOpen(row)
      }
      style={[list.row, { paddingRight: spacing.lg, minHeight: 48 }]}
    >
      <View style={list.status}>
        <ShieldCheck size={17} color={colors.statusAmberText} />
      </View>
      <View style={list.text}>
        <Text style={list.title} numberOfLines={1}>
          {row.title}
        </Text>
        {row.preview ? (
          <Text style={list.subtitle} numberOfLines={1}>
            {row.preview}
          </Text>
        ) : null}
      </View>
    </MotionPressable>
  ))
})
