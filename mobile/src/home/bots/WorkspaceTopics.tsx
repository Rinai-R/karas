import { Archive, MessagesSquare } from 'lucide-react-native'
import { useCallback, type ReactNode } from 'react'
import { ActivityIndicator, Text, View } from 'react-native'
import type { TopicSummary } from '../../../../src/shared/topics/topic-schema'
import { IconWell } from '../../components/icons/IconWell'
import { MotionPressable } from '../../components/MotionPressable'
import { formatEventTime } from '../../i18n/event-time-format'
import { intlLocaleFor } from '../../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../../i18n/use-mobile-translation'
import { useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { workspaceStylesSheet } from './bot-workspace-styles'
import { listPhoneTopics, type TopicClient } from './topic-operations'
import { useTopicRead } from './use-topic-read'

const supported = (topics: TopicSummary[] | null) => topics !== null

export type WorkspaceTopicsProps = {
  client: TopicClient | null
  ownerBotId: string
  onOpenTopic: (summary: TopicSummary) => void
}

export function WorkspaceTopics({
  client,
  ownerBotId,
  onOpenTopic,
  query,
  groupCount,
  children
}: WorkspaceTopicsProps & {
  query: string
  groupCount: number
  children: ReactNode
}) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(workspaceStylesSheet)
  const colors = useMobileColors()
  const locale = intlLocaleFor(useMobileUiLocale())
  const load = useCallback(
    (port: TopicClient, _previous: TopicSummary[] | null | undefined, signal: AbortSignal) =>
      listPhoneTopics(port, ownerBotId, signal),
    [ownerBotId]
  )
  const { value, failed, refresh } = useTopicRead(client, load, supported)
  const topics = query
    ? value?.filter((topic) => topic.title.toLocaleLowerCase(locale).includes(query))
    : value
  const legacy = value === null
  const total = legacy ? groupCount : (topics?.length ?? 0)
  return (
    <>
      <View style={styles.section}>
        <Text accessibilityRole="header" style={styles.heading}>
          {t('bots.workspace.topics', 'Topics')}
        </Text>
        {value === undefined && client && !failed ? (
          <ActivityIndicator color={colors.textSecondary} />
        ) : (
          <Text style={styles.secondary}>{total}</Text>
        )}
      </View>
      {failed && client ? (
        <MotionPressable style={styles.line} accessibilityRole="button" onPress={refresh}>
          <Text style={styles.secondary}>{t('bots.topic.loadFailed', 'Couldn’t load topics')}</Text>
          <Text style={styles.primary}>{t('common.retry', 'Retry')}</Text>
        </MotionPressable>
      ) : null}
      {topics?.length ? (
        <View style={styles.topics}>
          {topics.map((entry, index) => {
            const archived = entry.status === 'archived'
            return (
              <MotionPressable
                key={entry.id}
                style={styles.topic}
                accessibilityRole="button"
                disabled={!client}
                onPress={() => onOpenTopic(entry)}
              >
                <IconWell icon={archived ? Archive : MessagesSquare} size={36} />
                <View style={[styles.details, index > 0 && styles.topicDivider]}>
                  <View style={styles.row}>
                    <Text numberOfLines={1} style={styles.primary}>
                      {entry.title}
                    </Text>
                    <Text style={styles.time}>
                      {formatEventTime(Date.parse(entry.updatedAt), locale)}
                    </Text>
                  </View>
                  {archived || entry.unreadCount > 0 ? (
                    <Text style={styles.meta}>
                      {[
                        archived && t('bots.topic.archived', 'Archived'),
                        entry.unreadCount > 0 &&
                          `${t('bots.chats.unread', 'Unread')} · ${entry.unreadCount}`
                      ]
                        .filter(Boolean)
                        .join(' · ')}
                    </Text>
                  ) : null}
                </View>
              </MotionPressable>
            )
          })}
        </View>
      ) : !failed && value !== undefined && !total ? (
        <Text style={styles.secondary}>
          {query
            ? t('bots.workspace.noTopicsMatch', 'No matching topics.')
            : t('bots.workspace.noTopics', 'No topics yet.')}
        </Text>
      ) : null}
      {groupCount > 0 && !legacy ? (
        <View style={styles.section}>
          <Text accessibilityRole="header" style={styles.heading}>
            {t('bots.topic.groups', 'Group chats')}
          </Text>
          <Text style={styles.secondary}>{groupCount}</Text>
        </View>
      ) : null}
      {children}
    </>
  )
}
