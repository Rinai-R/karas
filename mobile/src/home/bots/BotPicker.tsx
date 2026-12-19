import { useRef } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import { ChevronRight, List, Users, X } from 'lucide-react-native'
import { triggerSelection } from '../../platform/haptics/haptics'
import { MobileBotAvatar } from '../../bots/MobileBotAvatar'
import { mobileBotAvatarSource } from '../../bots/host-bot-row-facts'
import { MotionPressable } from '../../components/MotionPressable'
import { BottomDrawer } from '../../components/bottom-drawer/BottomDrawer'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { botConversationStyles as sheet } from './bot-conversation-styles'
import { useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import type { HomeBotRow } from './home-bot-rows'
import type { ConversationBot } from './BotConversation'
export function status(bot: ConversationBot, t: ReturnType<typeof useMobileTranslation>) {
  if (bot.offline) {
    return t('home.conversation.offline', 'Offline')
  }
  if (!bot.dot) {
    return t('home.conversation.connecting', 'Connecting…')
  }
  if (bot.needsYou) {
    return t('home.conversation.pending', '{{count}} pending', { count: bot.needsYou })
  }
  if (bot.dot === 'working' || bot.workers?.working) {
    return t('home.conversation.running', 'Running')
  }
  return bot.bot.paused
    ? t('home.conversation.paused', 'Paused')
    : t('home.conversation.idle', 'Idle')
}

export function BotPicker({
  bot,
  rows,
  onSelect,
  onDirectory,
  visible,
  onClose
}: {
  bot: ConversationBot
  rows: readonly HomeBotRow[]
  onSelect: (row: ConversationBot) => void
  onDirectory?: () => void
  visible: boolean
  onClose: () => void
}) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(sheet)
  const colors = useMobileColors()
  const next = useRef<(() => void) | null>(null)
  const choose = (action: () => void) => {
    next.current = action
    onClose()
  }
  return (
    <BottomDrawer
      visible={visible}
      onClose={onClose}
      onAfterClose={() => {
        const action = next.current
        next.current = null
        action?.()
      }}
    >
      <View style={styles.heading}>
        <Text style={styles.headingText}>{t('home.conversation.switch', 'Switch bot')}</Text>
        <MotionPressable
          accessibilityRole="button"
          accessibilityLabel={t('common.close', 'Close')}
          onPress={onClose}
          hitSlop={8}
          style={styles.close}
        >
          <X size={18} color={colors.textPrimary} />
        </MotionPressable>
      </View>
      {rows.map((row) => {
        if (row.kind !== 'bot') {
          return null
        }
        const selected = row.key === bot.key
        const live = !row.offline && row.dot !== null
        const tint =
          live && row.needsYou > 0
            ? colors.statusAmberText
            : live && (row.dot === 'working' || row.workers?.working)
              ? colors.statusGreen
              : colors.textSecondary
        return (
          <MotionPressable
            key={row.key}
            accessibilityRole="button"
            accessibilityState={{ selected, disabled: !!row.offline }}
            disabled={row.offline}
            onPress={() => {
              if (!selected) {
                triggerSelection()
              }
              choose(() => onSelect(row))
            }}
            style={[styles.row, selected && styles.current, row.offline && styles.offline]}
          >
            <View style={[picker.avatar, selected && { borderColor: colors.textSecondary }]}>
              <MobileBotAvatar
                avatar={mobileBotAvatarSource(row.bot, row.computerKey)}
                size={40}
                circular
              />
            </View>
            <View style={styles.copy}>
              <View style={styles.line}>
                <Text style={styles.name} numberOfLines={1}>
                  {row.title}
                </Text>
                <View style={[picker.dot, { backgroundColor: tint }]} />
                <Text style={[styles.meta, picker.status, { color: tint }]} numberOfLines={1}>
                  {status(row, t)}
                </Text>
              </View>
              {!!row.preview && (
                <Text style={styles.preview} numberOfLines={1}>
                  {row.preview}
                </Text>
              )}
              <View style={styles.line}>
                <Users size={14} color={colors.textSecondary} />
                <Text style={styles.meta} numberOfLines={1}>
                  {row.workers
                    ? t('home.conversation.workers', '{{count}} workers running', {
                        count: row.workers.working,
                        defaultValue_one: '{{count}} worker running'
                      }) + ' · '
                    : ''}
                  {row.hostLabel}
                </Text>
              </View>
            </View>
          </MotionPressable>
        )
      })}
      {onDirectory && (
        <MotionPressable
          accessibilityRole="button"
          style={styles.directory}
          onPress={() => choose(onDirectory)}
        >
          <List size={20} color={colors.textSecondary} />
          <Text style={styles.name}>{t('home.conversation.all', 'All bots and groups')}</Text>
          <ChevronRight size={16} color={colors.textSecondary} />
        </MotionPressable>
      )}
    </BottomDrawer>
  )
}

const picker = StyleSheet.create({
  avatar: {
    padding: 2,
    margin: -3,
    borderWidth: 1,
    borderColor: 'transparent',
    borderRadius: 23
  },
  dot: { width: 6, height: 6, borderRadius: 3 },
  status: { maxWidth: '55%' }
})
