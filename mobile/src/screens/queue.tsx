import { StyleSheet, Text, View } from 'react-native'
import type { Computer } from '../desk/computer'
import { cardOf } from '../desk/markup'
import type { Leaving } from '../desk/outbox'
import type { Queued } from '../desk/types'
import { tr } from '../i18n'
import { useStyles, type Theme } from '../theme'
import { Press } from '../ui/basics'
import { Bubble } from './chat-items'
import { NotesCard } from './notes-card'

export type QueueAct = 'now' | 'edit' | 'remove'

/** What one sees of a message besides its text. */
export function queuedNote(message: Queued, held: boolean): string {
  if (message.edited === 'computer') {
    return tr('Being edited on the computer', '正在电脑上编辑')
  }
  if (message.why) {
    return tr(message.why.en, message.why.zh)
  }
  switch (message.state) {
    case 'sending':
      return tr('Sending…', '正在发送…')
    case 'next':
      return tr('Goes next', '马上发送')
    default:
      return held ? tr('Paused', '已暂停') : tr('Queued', '排队中')
  }
}

function Acts({ acts }: { acts: { label: string; danger?: boolean; act: () => void }[] }) {
  const s = useStyles(make)
  return (
    <View style={s.acts}>
      {acts.map(({ label, danger, act }) => (
        <Press key={label} style={s.act} onPress={act}>
          <Text style={[s.label, danger && s.danger]}>{label}</Text>
        </Press>
      ))}
    </View>
  )
}

const shownText = (text: string, files: string[]): string => [text, ...files].filter(Boolean).join('\n')

/** A message in the queue of the computer, or one that is from there and not in the conversation
 * yet. */
export function QueuedMessage({ message, computer, session, held, changing, onAct }: {
  message: Queued
  computer: Computer
  session: string
  held: boolean
  changing: boolean
  onAct: (act: QueueAct) => void
}) {
  const { notes, pictures = [] } = message
  const album = { computer, session, pictures }
  if (message.state === 'sent') {
    return notes ? <NotesCard notes={notes} album={album} /> : <Bubble text={message.text} />
  }
  // An edit on the phone that this page knows nothing of was left when the app was closed.
  const free = message.state === 'waiting' && message.edited !== 'computer' && !changing
  const note = changing ? tr('Editing', '正在编辑') : queuedNote(message, held)
  return (
    <View>
      {notes ? (
        <NotesCard notes={notes} album={album} waiting={note} />
      ) : (
        <Bubble text={shownText(message.text, message.files)} waiting={note} />
      )}
      {free && (
        <Acts
          acts={[
            { label: tr('Send now', '立即发送'), act: () => onAct('now') },
            ...(message.editable ? [{ label: tr('Edit', '编辑'), act: () => onAct('edit') }] : []),
            { label: tr('Remove', '删除'), danger: true, act: () => onAct('remove') }
          ]}
        />
      )}
    </View>
  )
}

/** A message the computer may not have. */
export function LeavingMessage({ message, onAgain, onRemove }: {
  message: Leaving
  onAgain: () => void
  onRemove: () => void
}) {
  const { state } = message
  const note = {
    going: tr('Sending…', '正在发送…'),
    taken: tr('Sending…', '正在发送…'),
    waiting: tr('Goes out when it is free', '等它空下来就发'),
    left: tr('Not sent: the app was closed before that', '没有发出去：还没发完，App 就关了'),
    unsure: tr(
      'The connection broke. It is not known whether this was sent, so look at the conversation first',
      '连接断了，不确定有没有发出去，请先看看对话里有没有'
    )
  }[state]
  return (
    <View>
      {message.notes ? (
        <NotesCard notes={cardOf(message.notes)} files={message.files.map((file) => file.uri)} waiting={note} />
      ) : (
        <Bubble text={shownText(message.text, message.files.map((file) => file.name))} waiting={note} />
      )}
      {(state === 'left' || state === 'unsure') && (
        <Acts
          acts={[
            { label: tr('Send again', '再发一次'), act: onAgain },
            { label: tr('Remove', '删除'), danger: true, act: onRemove }
          ]}
        />
      )}
    </View>
  )
}

/** Says something about the queue above the composer, with what can be done about it. */
export function QueueBar({ text, action, warns, onPress }: {
  text: string
  action: string
  warns?: boolean
  onPress: () => void
}) {
  const s = useStyles(make)
  return (
    <View style={[s.bar, warns && s.warns]}>
      <Text style={[s.barText, warns && s.warnsText]}>{text}</Text>
      <Press style={s.barAct} onPress={onPress}>
        <Text style={s.label}>{action}</Text>
      </Press>
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    acts: { flexDirection: 'row', justifyContent: 'flex-end', gap: 4, marginTop: -14, marginBottom: 8 },
    act: { minHeight: 36, justifyContent: 'center', paddingHorizontal: 8 },
    label: { fontSize: 13.5, lineHeight: 19, fontWeight: '500', color: t.actionText },
    danger: { color: t.answerCardDestructiveText },
    bar: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 8,
      marginHorizontal: 16,
      marginTop: 4,
      paddingLeft: 14,
      paddingRight: 6,
      minHeight: 44,
      borderRadius: 16,
      backgroundColor: t.composerControl
    },
    warns: { backgroundColor: t.agentQuestionTint },
    barText: { flex: 1, minWidth: 0, paddingVertical: 8, fontSize: 13.5, lineHeight: 19, color: t.textSecondary },
    warnsText: { color: t.agentQuestionText, fontWeight: '500' },
    barAct: { minHeight: 36, justifyContent: 'center', paddingHorizontal: 10 }
  })
