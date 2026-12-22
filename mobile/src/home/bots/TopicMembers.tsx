import { Bell, BellOff, Bot, RotateCw, User, X } from 'lucide-react-native'
import { useRef, useState } from 'react'
import { ActivityIndicator, Text, View } from 'react-native'
import type { TopicMemberRecord } from '../../../../src/shared/topics/topic-schema'
import { BottomDrawer } from '../../components/bottom-drawer/BottomDrawer'
import { IconWell } from '../../components/icons/IconWell'
import { MotionPressable } from '../../components/MotionPressable'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { runRpcOperation } from '../../transport/rpc/rpc-operation'
import { RpcRefusedError } from '../../transport/rpc/rpc-refused-error'
import {
  topicNotifications,
  topicRetry,
  type PhoneTopic,
  type TopicClient
} from './topic-operations'
import { topicStyles } from './topic-styles'

export function TopicMembers({
  client,
  detail,
  names,
  visible,
  onClose,
  refresh
}: {
  client: TopicClient | null
  detail: PhoneTopic
  names: ReadonlyMap<string, string>
  visible: boolean
  onClose: () => void
  refresh: () => void
}) {
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(topicStyles)
  const [busy, setBusy] = useState<string>()
  const [error, setError] = useState<string>()
  const writing = useRef(false)
  const archived = detail.topic.status === 'archived'
  async function update(member: TopicMemberRecord, retry: boolean) {
    if (writing.current || !client || archived) {
      return
    }
    writing.current = true
    const { participantId, topicId } = member
    setBusy(participantId)
    setError(undefined)
    try {
      if (retry) {
        const result = await runRpcOperation(
          client,
          topicRetry,
          { topicId, participantId },
          { failWhenDisconnected: true }
        )
        if (!result.woken) {
          setError(
            t('bots.topic.notNotified', 'Not notified · {{names}}', {
              names: names.get(participantId)
            })
          )
        }
      } else {
        await runRpcOperation(
          client,
          topicNotifications,
          {
            topicId,
            participantId,
            notificationMode: member.notificationMode === 'muted' ? 'mentions' : 'muted'
          },
          { failWhenDisconnected: true }
        )
      }
    } catch (reason) {
      setError(
        reason instanceof RpcRefusedError && reason.message
          ? reason.message
          : t('bots.topic.updateFailed', 'Couldn’t update notifications.')
      )
    } finally {
      writing.current = false
      setBusy(undefined)
      refresh()
    }
  }
  return (
    <BottomDrawer visible={visible} onClose={onClose} dismissible={!busy}>
      <View style={styles.sheet}>
        <View style={styles.nav}>
          <Text accessibilityRole="header" style={styles.title}>
            {t('bots.topic.members', 'Members')} · {detail.members.length}
          </Text>
          <MotionPressable
            accessibilityRole="button"
            accessibilityLabel={t('common.close', 'Close')}
            disabled={!!busy}
            onPress={onClose}
            style={styles.round}
          >
            <X size={18} color={colors.textPrimary} />
          </MotionPressable>
        </View>
        {detail.item ? (
          <Text style={styles.notice}>
            #{detail.item.number} · {detail.item.title} · {detail.item.status}
          </Text>
        ) : null}
        {detail.topic.wakesPaused ? (
          <Text style={styles.notice}>
            {t('bots.topic.paused', 'Notifications are paused until your next message.')}
          </Text>
        ) : null}
        {error ? (
          <Text accessibilityRole="alert" style={styles.notice}>
            {error}
          </Text>
        ) : null}
        {detail.members.map((member) => {
          const { participantId: id, participantKind, hostId, pendingWake } = member
          const name = names.get(id) ?? id
          const muted = member.notificationMode === 'muted'
          const notification = !member.wakeable
            ? t('bots.topic.silent', 'No notification')
            : muted
              ? t('bots.topic.muted', 'Muted')
              : t('bots.topic.mentions', 'Mentions')
          const waiting = detail.waiting.get(id)
          const lastPost = detail.lastPosts.get(id)
          const action = muted
            ? t('bots.topic.unmute', 'Notify on mentions')
            : t('bots.topic.mute', 'Mute mentions')
          return (
            <View style={[styles.row, styles.member]} key={id}>
              <IconWell icon={participantKind === 'bot' ? Bot : User} />
              <View style={styles.details}>
                <Text style={styles.author}>{name}</Text>
                <Text style={styles.meta}>
                  {[
                    hostId !== 'local' && hostId,
                    participantKind !== 'human' && notification,
                    member.lastReadSeq > 0 &&
                      t('bots.topic.read', 'Read #{{seq}}', { seq: member.lastReadSeq }),
                    lastPost && t('bots.topic.posted', 'Posted #{{seq}}', { seq: lastPost })
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </Text>
                {waiting ? <Text style={styles.secondary}>{waiting}</Text> : null}
                {pendingWake ? (
                  <Text style={styles.secondary}>
                    {pendingWake.reason === 'offline'
                      ? t('home.conversation.offline', 'Offline')
                      : t('bots.topic.unreachable', 'Unreachable')}{' '}
                    · #{pendingWake.seq}
                  </Text>
                ) : null}
              </View>
              {busy === id ? (
                <ActivityIndicator color={colors.textSecondary} />
              ) : !archived && participantKind !== 'human' && member.wakeable ? (
                <>
                  {pendingWake && !muted ? (
                    <MotionPressable
                      accessibilityRole="button"
                      style={styles.round}
                      accessibilityLabel={`${t('common.retry', 'Retry')}, ${name}`}
                      disabled={!client || !!busy}
                      onPress={() => update(member, true)}
                    >
                      <RotateCw size={18} color={colors.textPrimary} />
                    </MotionPressable>
                  ) : null}
                  <MotionPressable
                    accessibilityRole="button"
                    accessibilityLabel={`${action}, ${name}`}
                    disabled={!client || !!busy}
                    style={styles.round}
                    onPress={() => update(member, false)}
                  >
                    {muted ? (
                      <BellOff size={18} color={colors.textPrimary} />
                    ) : (
                      <Bell size={18} color={colors.textPrimary} />
                    )}
                  </MotionPressable>
                </>
              ) : null}
            </View>
          )
        })}
      </View>
    </BottomDrawer>
  )
}
