import { FileText } from 'lucide-react-native'
import { useEffect, useMemo, useRef, useState } from 'react'
import { ActivityIndicator, FlatList, Text, View } from 'react-native'
import { topicArchiveForReader } from '../../../../src/shared/topics/topic-archive-markdown'
import {
  TOPIC_READ_DEFAULT_LIMIT,
  type TopicEventRecord
} from '../../../../src/shared/topics/topic-schema'
import { IconWell } from '../../components/icons/IconWell'
import { MobileMarkdown } from '../../components/markdown/MobileMarkdown'
import { MotionPressable } from '../../components/MotionPressable'
import { formatEventTime } from '../../i18n/event-time-format'
import { intlLocaleFor } from '../../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../../i18n/use-mobile-translation'
import { useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { readTopicPage, type TopicClient } from './topic-operations'
import { topicStyles } from './topic-styles'

type MessageProps = {
  client: TopicClient | null
  names: ReadonlyMap<string, string>
  event: TopicEventRecord
  question?: TopicEventRecord
}

function QuestionQuote({ client, names, question, event }: MessageProps) {
  const styles = useThemedStyles(topicStyles)
  const t = useMobileTranslation()
  const [earlier, setEarlier] = useState<TopicEventRecord>()
  const [failed, setFailed] = useState(false)
  const { topicId, resolvesSeq } = event
  useEffect(() => {
    if (!client || question || earlier || failed || !resolvesSeq) {
      return
    }
    // A decision often quotes a question outside the visible page.
    const controller = new AbortController()
    void readTopicPage(client, topicId, resolvesSeq - 1, 1, controller.signal)
      .then(([row]) => {
        if (!controller.signal.aborted) {
          if (row) {
            setEarlier(row)
          } else {
            setFailed(true)
          }
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setFailed(true)
        }
      })
    return () => controller.abort()
  }, [client, topicId, resolvesSeq, question, earlier, failed])
  const quoted = question ?? earlier
  return (
    <View style={styles.quote}>
      <Text style={styles.author}>
        {quoted ? names.get(quoted.authorId) : t('bots.topic.question', 'Question')} · #
        {resolvesSeq}
      </Text>
      {quoted ? (
        <Text numberOfLines={3} style={styles.secondary}>
          {quoted.digest}
        </Text>
      ) : failed ? (
        <MotionPressable
          accessibilityRole="button"
          disabled={!client}
          style={styles.row}
          onPress={() => setFailed(false)}
        >
          <Text style={styles.notice}>
            {t('bots.topic.quoteFailed', 'Couldn’t load the question.')}
          </Text>
          <Text style={styles.action}>{t('common.retry', 'Retry')}</Text>
        </MotionPressable>
      ) : null}
    </View>
  )
}

function TopicMessage({
  client,
  names,
  event,
  question,
  finalArchive
}: MessageProps & { finalArchive: boolean }) {
  const styles = useThemedStyles(topicStyles)
  const locale = intlLocaleFor(useMobileUiLocale())
  const t = useMobileTranslation()
  const own = event.authorKind === 'human'
  const kind =
    event.kind === 'question'
      ? t('bots.topic.question', 'Question')
      : event.kind === 'decision'
        ? t('bots.topic.decision', 'Decision')
        : event.kind === 'summary'
          ? t('bots.topic.summary', 'Summary')
          : null
  const body = event.body.trim()
  return (
    <View style={[styles.message, own && styles.own]}>
      <View style={styles.byline}>
        <Text style={styles.author} numberOfLines={1}>
          {names.get(event.authorId) ?? event.authorId}
        </Text>
        {kind ? <Text style={styles.meta}>{kind}</Text> : null}
        <Text style={styles.meta}>{formatEventTime(Date.parse(event.createdAt), locale)}</Text>
      </View>
      <View style={[styles.bubble, own && styles.ownBubble]}>
        {event.resolvesSeq ? (
          <QuestionQuote client={client} names={names} event={event} question={question} />
        ) : null}
        {event.mentions.length ? (
          <Text style={styles.author}>
            {event.mentions.map((id) => `@${names.get(id) ?? id}`).join(' ')}
          </Text>
        ) : null}
        <Text selectable style={styles.body}>
          {event.digest}
        </Text>
        {body && body !== event.digest.trim() ? (
          event.kind === 'summary' ? (
            <MobileMarkdown
              content={
                finalArchive
                  ? (topicArchiveForReader(body, Array.from(names.values())) ?? body)
                  : body
              }
            />
          ) : (
            <Text selectable style={styles.body}>
              {body}
            </Text>
          )
        ) : null}
        {Array.from(new Set(event.artifacts), (path) => (
          <View style={styles.artifact} key={path}>
            <IconWell icon={FileText} />
            <View style={styles.details}>
              <Text numberOfLines={1} style={styles.author}>
                {path.split(/[\\/]/).at(-1) || path}
              </Text>
              <Text selectable style={styles.path}>
                {path}
              </Text>
            </View>
          </View>
        ))}
      </View>
    </View>
  )
}

export function TopicTranscript({
  archived,
  client,
  events,
  names
}: {
  client: TopicClient | null
  archived: boolean
  events: TopicEventRecord[]
  names: ReadonlyMap<string, string>
}) {
  const styles = useThemedStyles(topicStyles)
  const colors = useMobileColors()
  const t = useMobileTranslation()
  const [history, setHistory] = useState<TopicEventRecord[]>([])
  const [state, setState] = useState<'ready' | 'reading' | 'failed'>('ready')
  const pending = useRef<AbortController | null>(null)
  useEffect(() => () => pending.current?.abort(), [])
  const newestFirst = useMemo(() => {
    const rows = events.toReversed()
    for (let i = history.length - 1; i >= 0; i--) {
      rows.push(history[i]!)
    }
    return rows
  }, [history, events])
  const first = newestFirst.at(-1)
  async function earlier() {
    if (!client || !first || pending.current) {
      return
    }
    const controller = new AbortController()
    pending.current = controller
    setState('reading')
    const limit = Math.min(TOPIC_READ_DEFAULT_LIMIT, first.seq - 1)
    try {
      const page = await readTopicPage(
        client,
        first.topicId,
        first.seq - 1 - limit,
        limit,
        controller.signal
      )
      if (controller.signal.aborted) {
        return
      }
      if (page.length !== limit) {
        setState('failed')
        return
      }
      setHistory((previous) => page.concat(previous))
      setState('ready')
    } catch {
      if (!controller.signal.aborted) {
        setState('failed')
      }
    } finally {
      pending.current = null
    }
  }
  if (!first) {
    return (
      <View style={styles.details}>
        <Text style={styles.notice}>{t('bots.topic.empty', 'No messages yet.')}</Text>
      </View>
    )
  }
  return (
    <FlatList
      inverted
      data={newestFirst}
      keyExtractor={(entry) => entry.id}
      contentContainerStyle={styles.history}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="on-drag"
      renderItem={({ item }) => (
        <TopicMessage
          event={item}
          finalArchive={archived && item === newestFirst[0]}
          client={client}
          names={names}
          question={
            item.resolvesSeq ? newestFirst[newestFirst[0]!.seq - item.resolvesSeq] : undefined
          }
        />
      )}
      ListFooterComponent={
        first.seq > 1 ? (
          <MotionPressable
            disabled={!client || state === 'reading'}
            onPress={earlier}
            accessibilityRole="button"
            style={styles.row}
          >
            {state === 'reading' ? (
              <ActivityIndicator color={colors.textSecondary} />
            ) : (
              <Text style={styles.action}>
                {state === 'failed'
                  ? t('common.retry', 'Retry')
                  : t('bots.topic.earlier', 'Show earlier messages')}
              </Text>
            )}
          </MotionPressable>
        ) : undefined
      }
    />
  )
}
