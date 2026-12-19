import { ActivityIndicator, Text, View } from 'react-native'
import { MessageSquare, SlidersHorizontal, X } from 'lucide-react-native'
import { useThemedStyles } from '../../theme/themed-styles'
import { workspaceStylesSheet as stylesSheet } from './bot-workspace-styles'
import type { WorkspaceTopic } from './bot-workspace-rows'
import type { HomeBotRow } from './home-bot-rows'
import type { usePhoneBotChatTree } from '../../bots/use-phone-bot-chat-tree'
import { MobileBotFaceStack } from '../../bots/MobileBotFaceStack'
import { MotionPressable } from '../../components/MotionPressable'
import { AutoHeight } from '../../components/motion/AutoHeight'
import { triggerSelection } from '../../platform/haptics/haptics'
import { formatEventTime } from '../../i18n/event-time-format'
import { intlLocaleFor } from '../../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../../i18n/use-mobile-translation'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
export const filters = ['needs-you', 'running', 'finished'] as const
export type Filter = (typeof filters)[number]
type WorkspaceProps = { onOpenBot: (row: HomeBotRow) => void }
export function BotWorkspaceHeader({
  searching,
  totals,
  status,
  setStatus,
  counts,
  labels,
  matchingTopics,
  onOpenBot,
  query,
  visibleCount,
  filterTitle,
  onFilter,
  filterLabel,
  clear,
  connected,
  hostLabel,
  tree,
  empty
}: WorkspaceProps & {
  searching: boolean
  totals: Filter[]
  status: Filter | null
  setStatus: (value: Filter | null) => void
  counts: Record<Filter, number>
  labels: Record<Filter, string>
  matchingTopics: WorkspaceTopic[]
  query: string
  visibleCount: number
  filterTitle: string
  onFilter: () => void
  filterLabel: string
  clear: () => void
  connected: boolean
  hostLabel: string
  tree: ReturnType<typeof usePhoneBotChatTree>
  empty: boolean
}) {
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  return (
    <View>
      {!searching ? (
        <>
          <Text accessibilityRole="header" style={styles.title}>
            {t('bots.workspace.title', 'Workspace')}
          </Text>
          <View style={styles.totals}>
            {totals.map((key, index) => (
              <View key={key} style={styles.total}>
                {index > 0 ? <View style={styles.dot} /> : null}
                <MotionPressable
                  accessibilityRole="button"
                  accessibilityState={{ selected: status === key }}
                  onPress={() => {
                    triggerSelection()
                    setStatus(status === key ? null : key)
                  }}
                  style={styles.totalButton}
                >
                  <Text
                    style={[
                      styles.number,
                      key === 'needs-you' && styles.amber,
                      key === 'running' && styles.green
                    ]}
                  >
                    {counts[key]}
                  </Text>
                  <Text style={[styles.secondary, key === 'needs-you' && styles.amber]}>
                    {labels[key]}
                  </Text>
                </MotionPressable>
              </View>
            ))}
          </View>
        </>
      ) : null}
      <View style={styles.section}>
        <Text accessibilityRole="header" style={styles.heading}>
          {t('bots.workspace.topics', 'Topics')}
        </Text>
        <Text style={styles.secondary}>{matchingTopics.length}</Text>
      </View>
      <AutoHeight>
        {matchingTopics.length ? (
          <View style={styles.topics}>
            {matchingTopics.map((entry, index) => (
              <TopicRow key={entry.key} topic={entry} divider={index > 0} onOpen={onOpenBot} />
            ))}
          </View>
        ) : (
          <Text style={styles.secondary}>
            {query
              ? t('bots.workspace.noTopicsMatch', 'No matching topics.')
              : t('bots.workspace.noTopics', 'No topics yet.')}
          </Text>
        )}
      </AutoHeight>
      <View style={[styles.section, styles.workerHeading]}>
        <Text accessibilityRole="header" style={styles.heading}>
          {t('bots.workspace.workers', 'Workers')}
        </Text>
        {tree.kind === 'tree' && connected ? (
          <Text style={styles.secondary}>{visibleCount}</Text>
        ) : null}
        <MotionPressable
          accessibilityRole="button"
          accessibilityLabel={filterTitle}
          style={styles.filter}
          onPress={onFilter}
        >
          <Text style={styles.meta} numberOfLines={1}>
            {filterLabel
              ? t('bots.workspace.filtered', 'Filtered')
              : t('bots.workspace.recent', 'Recent activity')}
          </Text>
          <SlidersHorizontal size={15} color={colors.textSecondary} />
        </MotionPressable>
      </View>
      {filterLabel ? (
        <MotionPressable
          style={styles.clear}
          accessibilityRole="button"
          accessibilityLabel={t('bots.items.filter.clearAll', 'Clear filters')}
          onPress={clear}
        >
          <Text numberOfLines={1} style={styles.meta}>
            {filterLabel}
          </Text>
          <X size={15} color={colors.textSecondary} />
        </MotionPressable>
      ) : null}
      {!connected ? (
        <Text style={styles.secondary}>
          {t('bots.items.write.offline', '{{host}} is offline.', { host: hostLabel })}
        </Text>
      ) : tree.refreshFailed ? (
        <MotionPressable style={styles.line} accessibilityRole="button" onPress={tree.retry}>
          <Text style={styles.secondary}>
            {t('bots.activity.readFailedTitle', 'Couldn’t load activity')}
          </Text>
          <Text style={styles.primary}>{t('common.retry', 'Retry')}</Text>
        </MotionPressable>
      ) : tree.kind === 'loading' ? (
        <ActivityIndicator color={colors.textSecondary} />
      ) : empty ? (
        <Text style={styles.secondary}>
          {filterLabel || query
            ? t('bots.workspace.noMatch', 'No matching workers.')
            : t('bots.workspace.empty', 'No workers yet.')}
        </Text>
      ) : null}
    </View>
  )
}
function TopicRow({
  topic,
  onOpen,
  divider
}: {
  topic: WorkspaceTopic
  onOpen: WorkspaceProps['onOpenBot']
  divider: boolean
}) {
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const locale = intlLocaleFor(useMobileUiLocale())
  const time = formatEventTime(topic.activityAt || topic.group.createdAt, locale)
  return (
    <MotionPressable
      style={styles.topic}
      accessibilityRole="button"
      accessibilityLabel={[
        topic.title,
        topic.unread && t('bots.chats.unread', 'Unread'),
        topic.preview,
        time
      ]
        .filter(Boolean)
        .join(', ')}
      onPress={() => onOpen(topic)}
    >
      {topic.faces.length ? (
        <MobileBotFaceStack faces={topic.faces} slot={44} ringColor={colors.sheetGroup} />
      ) : (
        <MessageSquare size={24} color={colors.textSecondary} />
      )}
      <View style={[styles.details, divider && styles.topicDivider]}>
        <View style={styles.row}>
          <Text numberOfLines={1} style={styles.primary}>
            {topic.title}
          </Text>
          <Text style={styles.time}>{time}</Text>
        </View>
        <View style={styles.row}>
          <Text numberOfLines={1} style={[styles.meta, styles.preview]}>
            {topic.preview}
          </Text>
          {topic.unread ? <View style={styles.unread} /> : null}
        </View>
      </View>
    </MotionPressable>
  )
}
