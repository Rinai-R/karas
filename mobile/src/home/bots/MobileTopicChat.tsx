import { ChevronLeft, CircleHelp, RefreshCw, Users } from 'lucide-react-native'
import { useCallback, useMemo, useState, useSyncExternalStore } from 'react'
import { ActivityIndicator, Text, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import type { TopicOpenQuestion, TopicSummary } from '../../../../src/shared/topics/topic-schema'
import { IconWell } from '../../components/icons/IconWell'
import { MotionPressable } from '../../components/MotionPressable'
import { ActionSheetModal } from '../../components/sheets/ActionSheetModal'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useBackClaim } from '../../navigation/use-back-claim'
import { useKeyboardOcclusion } from '../../platform/keyboard/keyboard-occlusion'
import { useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { homeDockBottom } from '../tabs/home-tabs'
import type { WorkspaceBot, WorkspaceWorker } from './bot-workspace-rows'
import type { HomeBotRow } from './home-bot-rows'
import {
  emptyTopicDraft,
  reconcileTopicDraft,
  TopicComposer,
  type TopicDraft
} from './TopicComposer'
import { TopicMembers } from './TopicMembers'
import { TopicTranscript } from './TopicTranscript'
import { readPhoneTopic, type PhoneTopic, type TopicClient } from './topic-operations'
import { topicParticipantNames } from './topic-participants'
import { topicStyles } from './topic-styles'
import { useTopicRead } from './use-topic-read'

// Home removes the workspace on disconnect. A late RPC and the reopened chat share one draft.
const drafts = new Map<string, TopicDraftStore>()

class TopicDraftStore {
  private current = emptyTopicDraft
  private readonly listeners = new Set<() => void>()
  constructor(private readonly key: string) {}

  read = () => this.current
  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }
  setDraft = (update: (draft: TopicDraft) => TopicDraft) => {
    const next = update(this.current)
    if (this.current === next) {
      return
    }
    this.current = next
    if (next.pending || next.text || next.mentions.length || next.answer) {
      drafts.set(this.key, this)
    } else {
      drafts.delete(this.key)
    }
    this.listeners.forEach((listener) => listener())
  }
}

// Archiving can land between reading the events and fetching the details.
const active = (detail: PhoneTopic) =>
  detail.topic.status === 'active' || detail.events.at(-1)?.kind !== 'summary'

export function MobileTopicChat({
  client,
  owner,
  summary,
  rows,
  workers,
  onBack
}: {
  client: TopicClient | null
  owner: WorkspaceBot
  summary: TopicSummary
  rows: readonly HomeBotRow[]
  workers: readonly WorkspaceWorker[]
  onBack: () => void
}) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(topicStyles)
  const colors = useMobileColors()
  const bottom = homeDockBottom(useSafeAreaInsets().bottom, useKeyboardOcclusion())
  const [sheet, setSheet] = useState<'questions' | 'members' | null>(null)
  const key = `${owner.placeKey}\0${summary.id}`
  const store = useMemo(() => drafts.get(key) ?? new TopicDraftStore(key), [key])
  const draft = useSyncExternalStore(store.subscribe, store.read)
  const { setDraft } = store
  const setAnswer = (answer: TopicOpenQuestion) => setDraft((current) => ({ ...current, answer }))
  const [busy, setBusy] = useState(false)
  useBackClaim(() => {
    if (sheet) {
      setSheet(null)
    } else {
      onBack()
    }
    return true
  })
  const load = useCallback(
    async (
      port: TopicClient,
      previous: PhoneTopic | undefined,
      signal: AbortSignal,
      refresh: boolean
    ) => {
      const next = await readPhoneTopic(port, summary, previous, signal, refresh)
      if (!signal.aborted && (refresh || previous?.events !== next.events)) {
        setDraft((current) => reconcileTopicDraft(current, next))
      }
      return next
    },
    [summary, setDraft]
  )
  const { value: detail, failed, refresh } = useTopicRead(client, load, active)
  const names = useMemo(
    () => topicParticipantNames(detail?.members ?? [], owner, rows, workers, t),
    [detail?.members, owner, rows, workers, t]
  )
  const archived = (detail?.topic ?? summary).status === 'archived'
  const questions = detail?.openQuestions ?? []
  const first = questions.find((question) => question.asksYou) ?? questions[0]
  const pending = t('bots.topic.pending', 'Open decisions')
  return (
    <View style={[styles.screen, { paddingBottom: bottom }]}>
      <View style={styles.nav}>
        <MotionPressable
          style={styles.round}
          accessibilityRole="button"
          accessibilityLabel={t('common.back', 'Back')}
          onPress={onBack}
        >
          <ChevronLeft size={21} color={colors.textPrimary} />
        </MotionPressable>
        <Text accessibilityRole="header" style={styles.title} numberOfLines={1}>
          {detail?.topic.title ?? summary.title}
        </Text>
        <MotionPressable
          style={styles.round}
          accessibilityRole="button"
          accessibilityLabel={t('common.refresh', 'Refresh')}
          disabled={!client}
          onPress={refresh}
        >
          <RefreshCw size={18} color={colors.textPrimary} />
        </MotionPressable>
        <MotionPressable
          style={styles.round}
          accessibilityRole="button"
          accessibilityLabel={t('bots.topic.members', 'Members')}
          disabled={!detail}
          onPress={() => {
            setSheet('members')
            refresh()
          }}
        >
          <Users size={20} color={colors.textPrimary} />
        </MotionPressable>
      </View>
      {!client ? (
        <Text style={styles.notice}>
          {t('bots.items.write.offline', '{{host}} is offline.', { host: owner.hostLabel })}
        </Text>
      ) : failed ? (
        <MotionPressable style={styles.row} accessibilityRole="button" onPress={refresh}>
          <Text style={styles.notice}>{t('bots.topic.loadFailed', 'Couldn’t load topics')}</Text>
          <Text style={styles.action}>{t('common.retry', 'Retry')}</Text>
        </MotionPressable>
      ) : !detail ? (
        <ActivityIndicator color={colors.textSecondary} />
      ) : null}
      {detail ? (
        <>
          {first && !archived ? (
            <MotionPressable
              accessibilityRole="button"
              style={[styles.row, styles.pinned]}
              disabled={busy || !client}
              onPress={() => (questions.length === 1 ? setAnswer(first) : setSheet('questions'))}
            >
              <IconWell icon={CircleHelp} />
              <View style={styles.details}>
                <Text style={styles.author}>
                  {pending} · {questions.length}
                </Text>
                <Text numberOfLines={2} style={styles.meta}>
                  {names.get(first.authorId)} · {first.digest}
                </Text>
              </View>
              <Text style={styles.action}>{t('session.smartKeys.answer', 'Answer')}</Text>
            </MotionPressable>
          ) : null}
          <TopicTranscript
            client={client}
            events={detail.events}
            names={names}
            archived={archived}
          />
          {archived ? (
            <Text style={styles.notice}>{t('bots.topic.archived', 'Archived')}</Text>
          ) : (
            <TopicComposer
              client={client}
              detail={detail}
              names={names}
              draft={draft}
              setDraft={setDraft}
              refresh={refresh}
              sending={busy}
              onBusy={setBusy}
            />
          )}
          <TopicMembers
            visible={sheet === 'members'}
            onClose={() => setSheet(null)}
            client={client}
            detail={detail}
            names={names}
            refresh={refresh}
          />
          <ActionSheetModal
            visible={sheet === 'questions'}
            title={pending}
            onClose={() => setSheet(null)}
            actions={questions.map((question) => ({
              id: String(question.seq),
              label: question.digest,
              hint: `${names.get(question.authorId)} · #${question.seq}`,
              icon: CircleHelp,
              onPress: () => setAnswer(question)
            }))}
          />
        </>
      ) : null}
    </View>
  )
}
