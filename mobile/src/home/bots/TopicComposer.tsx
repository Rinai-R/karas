import { ArrowUp, AtSign, Bot, User, X } from 'lucide-react-native'
import { useRef, useState } from 'react'
import { ActivityIndicator, Text, TextInput, View } from 'react-native'
import type { TopicOpenQuestion, TopicPostInput } from '../../../../src/shared/topics/topic-schema'
import { MotionPressable } from '../../components/MotionPressable'
import { ActionSheetModal } from '../../components/sheets/ActionSheetModal'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { randomV4Uuid } from '../../platform/random-v4-uuid'
import { useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { runRpcOperation } from '../../transport/rpc/rpc-operation'
import { RpcRefusedError } from '../../transport/rpc/rpc-refused-error'
import { topicPost, type PhoneTopic, type TopicClient } from './topic-operations'
import { topicStyles } from './topic-styles'

type TopicPost = TopicPostInput & { clientMessageId: string }

export type TopicDraft = {
  text: string
  mentions: string[]
  answer: TopicOpenQuestion | null
  notice?: string
  pending?: { post: TopicPost; text: string }
}

export const emptyTopicDraft: TopicDraft = { text: '', mentions: [], answer: null }

function sameRecipients(mentions: string[], previous: string[] | undefined): boolean {
  const recipients = new Set(previous)
  return new Set(mentions).size === recipients.size && mentions.every((id) => recipients.has(id))
}

function confirmPost(draft: TopicDraft, id: string, notice?: string): TopicDraft {
  const attempt = draft.pending
  if (attempt?.post.clientMessageId !== id) {
    return draft
  }
  return draft.text === attempt.text &&
    sameRecipients(draft.mentions, attempt.post.mentions) &&
    draft.answer?.seq === attempt.post.resolvesSeq
    ? { ...emptyTopicDraft, notice }
    : { ...draft, pending: undefined, notice: undefined }
}

// A read can confirm a committed post whose reply was lost. Never clear a newer draft.
export function reconcileTopicDraft(draft: TopicDraft, detail: PhoneTopic): TopicDraft {
  const id = draft.pending?.post.clientMessageId
  return id && detail.events.some((entry) => entry.clientMessageId === id)
    ? confirmPost(draft, id)
    : draft
}

export function TopicComposer({
  client,
  detail,
  names,
  draft,
  setDraft,
  refresh,
  sending,
  onBusy
}: {
  client: TopicClient | null
  detail: PhoneTopic
  names: ReadonlyMap<string, string>
  draft: TopicDraft
  setDraft: (update: (draft: TopicDraft) => TopicDraft) => void
  refresh: () => void
  sending: boolean
  onBusy: (busy: boolean) => void
}) {
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(topicStyles)
  const { text, mentions, answer, notice, pending } = draft
  const [picker, setPicker] = useState(false)
  const inFlight = useRef(false)
  const members = detail.members.filter((entry) => entry.participantKind !== 'human')
  const settled = answer && !detail.openQuestions.some((entry) => entry.seq === answer.seq)
  const disabled = !client || sending || !text.trim() || !!settled
  const mention = t('bots.topic.mention', 'Mention a member')
  const label = answer
    ? t('session.smartKeys.answer', 'Answer')
    : t('chat.agentMessage.event.message', 'Message')
  const toggle = (id: string) =>
    setDraft((current) => ({
      ...current,
      mentions: current.mentions.includes(id)
        ? current.mentions.filter((chosen) => chosen !== id)
        : [...current.mentions, id]
    }))
  async function send() {
    if (disabled || !client || inFlight.current) {
      return
    }
    inFlight.current = true
    onBusy(true)
    let attempt = pending
    try {
      const trimmed = text.trim()
      const lineEnd = trimmed.indexOf('\n')
      const first = lineEnd === -1 ? trimmed : trimmed.slice(0, lineEnd).trimEnd()
      const digest =
        first.length > 120
          ? `${first
              .slice(0, 119)
              .replace(/[\uD800-\uDBFF]$/, '')
              .trimEnd()}…`
          : first
      const body =
        digest !== first ? trimmed : lineEnd === -1 ? '' : trimmed.slice(lineEnd + 1).trim()
      const previous = pending?.post
      // An unconfirmed delivery can be retried without creating a second event or waking twice.
      const same =
        previous &&
        previous.digest === digest &&
        previous.body === body &&
        sameRecipients(mentions, previous.mentions) &&
        previous.resolvesSeq === answer?.seq
      const post: TopicPost = same
        ? previous
        : {
            topicId: detail.topic.id,
            digest,
            body,
            mentions,
            clientMessageId: randomV4Uuid(),
            ...(answer ? { kind: 'decision', resolvesSeq: answer.seq } : { kind: 'note' })
          }
      attempt = { post, text }
      setDraft((current) => ({ ...current, pending: attempt, notice: undefined }))
      const result = await runRpcOperation(client, topicPost, post, { failWhenDisconnected: true })
      if (
        result.event.topicId !== post.topicId ||
        result.event.clientMessageId !== post.clientMessageId
      ) {
        throw new Error('Unexpected topic post')
      }
      const missed = result.wakes
        .filter((wake) => !wake.woken)
        .map(({ participantId }) => names.get(participantId) ?? participantId)
      const messages = [
        result.itemSyncError &&
          t('bots.topic.syncPending', 'Sent. The linked item is waiting to sync.'),
        missed.length > 0 &&
          t('bots.topic.notNotified', 'Not notified · {{names}}', { names: missed.join(', ') })
      ].filter(Boolean)
      setDraft((current) => confirmPost(current, post.clientMessageId, messages.join('\n')))
    } catch (error) {
      const failure =
        error instanceof RpcRefusedError && error.message
          ? error.message
          : t('bots.topic.unconfirmed', 'Send unconfirmed. Retry with the same message.')
      setDraft((current) =>
        current.pending === attempt ? { ...current, notice: failure } : current
      )
    } finally {
      inFlight.current = false
      onBusy(false)
      refresh()
    }
  }
  return (
    <>
      {notice ? (
        <Text accessibilityRole="alert" style={styles.notice}>
          {notice}
        </Text>
      ) : null}
      <View style={styles.composer}>
        {answer ? (
          <View style={styles.row}>
            <View style={[styles.quote, styles.details]}>
              <Text style={styles.author}>
                {names.get(answer.authorId)} · #{answer.seq}
              </Text>
              <Text style={styles.secondary} numberOfLines={2}>
                {settled
                  ? t('bots.topic.settled', 'This question has already been answered.')
                  : answer.digest}
              </Text>
            </View>
            <MotionPressable
              accessibilityRole="button"
              accessibilityLabel={t('common.cancel', 'Cancel')}
              disabled={sending}
              onPress={() => setDraft((current) => ({ ...current, answer: null }))}
              style={styles.round}
            >
              <X size={18} color={colors.textPrimary} />
            </MotionPressable>
          </View>
        ) : null}
        {mentions.length ? (
          <View style={styles.chips}>
            {mentions.map((id) => (
              <MotionPressable
                key={id}
                accessibilityRole="button"
                disabled={sending}
                style={styles.chip}
                onPress={() => toggle(id)}
              >
                <Text numberOfLines={1} style={styles.author}>
                  @{names.get(id)}
                </Text>
                <X size={14} color={colors.textSecondary} />
              </MotionPressable>
            ))}
          </View>
        ) : null}
        <View style={styles.row}>
          {members.length ? (
            <MotionPressable
              accessibilityRole="button"
              accessibilityLabel={mention}
              style={styles.round}
              disabled={sending}
              onPress={() => setPicker(true)}
            >
              <AtSign size={20} color={colors.textPrimary} />
            </MotionPressable>
          ) : null}
          <TextInput
            multiline
            style={styles.field}
            value={text}
            onChangeText={(value) => setDraft((current) => ({ ...current, text: value }))}
            editable={!sending}
            accessibilityLabel={label}
            placeholder={label}
            placeholderTextColor={colors.textSecondary}
          />
          <MotionPressable
            accessibilityRole="button"
            accessibilityLabel={t('chat.ask.send', 'Send')}
            accessibilityState={{ disabled, busy: sending }}
            disabled={disabled}
            style={[styles.round, styles.send, disabled && styles.disabled]}
            onPress={send}
          >
            {sending ? (
              <ActivityIndicator color={colors.onCreateActionFill} />
            ) : (
              <ArrowUp size={21} color={colors.onCreateActionFill} />
            )}
          </MotionPressable>
        </View>
      </View>
      <ActionSheetModal
        visible={picker}
        title={mention}
        onClose={() => setPicker(false)}
        actions={members.map((member) => ({
          id: member.participantId,
          label: names.get(member.participantId) ?? member.participantId,
          icon: member.participantKind === 'bot' ? Bot : User,
          hint:
            member.notificationMode === 'muted' || !member.wakeable
              ? t('bots.topic.silent', 'No notification')
              : undefined,
          checked: mentions.includes(member.participantId),
          onPress: () => toggle(member.participantId)
        }))}
      />
    </>
  )
}
