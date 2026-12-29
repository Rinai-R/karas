import { useState, type ReactNode } from 'react'
import { StyleSheet, Text, TextInput, View, type TextInputProps } from 'react-native'
import { tr } from '../i18n'
import { draftOf, setDraft } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { Press } from './basics'
import { canDictate, useDictation } from './dictation'
import { Icon, type IconName } from './icon'
import { Appear, Pulse } from './motion'

export function useDraft(key: string): [string, (text: string) => void] {
  const [text, setText] = useState(() => draftOf(key))
  return [
    text,
    (next) => {
      setText(next)
      setDraft(key, next)
    }
  ]
}

function Round({ icon, label, onPress }: { icon: IconName; label: string; onPress: () => void }) {
  const s = useStyles(make)
  return (
    <Press style={s.round} onPress={onPress} accessibilityLabel={label}>
      <Icon name={icon} size={20} />
    </Press>
  )
}

export function Composer({
  text,
  onText,
  hint,
  files = [],
  onDropFile,
  onAttach,
  onOptions,
  onSend,
  onStop,
  ...input
}: {
  text: string
  onText: (text: string) => void
  hint: string
  files?: { name: string }[]
  onDropFile?: (at: number) => void
  onAttach?: () => void
  onOptions?: () => void
  onSend: () => void
  /** Shown instead of sending, while there is nothing to send. */
  onStop?: () => void
} & Pick<TextInputProps, 'autoFocus' | 'onSelectionChange'>) {
  const s = useStyles(make)
  const theme = useTheme()
  const ready = !!text.trim() || files.length > 0
  const stops = !ready && !!onStop
  const dictation = useDictation(text, onText)
  const { listening } = dictation
  // Once the text wraps it gets the whole width, until it is shorter again than when it did.
  const [wrapped, setWrapped] = useState<number>()
  const tall = text.includes('\n') || (wrapped !== undefined && text.length >= wrapped)
  let action: ReactNode
  const kind = listening ? 'listen' : stops ? 'stop' : ready || !canDictate() ? 'send' : 'speak'
  if (listening) {
    action = (
      <Press style={[s.round, s.send]} onPress={dictation.stop} accessibilityLabel={tr('Stop listening', '说完了')}>
        <Pulse>
          <Icon name="Mic" size={20} color={theme.onActionFill} />
        </Pulse>
      </Press>
    )
  } else if (kind === 'speak') {
    action = <Round icon="Mic" label={tr('Dictate', '语音输入')} onPress={() => void dictation.start()} />
  } else if (stops) {
    action = (
      <Press style={[s.round, s.stop]} onPress={onStop} accessibilityLabel={tr('Stop', '停止')}>
        <View style={s.square} />
      </Press>
    )
  } else {
    action = (
      <Press style={[s.round, s.send]} disabled={!ready} onPress={onSend} accessibilityLabel={tr('Send', '发送')}>
        <Icon name="ArrowUp" size={20} color={theme.onActionFill} weight={2} />
      </Press>
    )
  }
  return (
    <View style={s.box}>
      {files.length > 0 && (
        <View style={s.files}>
          {files.map((file, at) => (
            <Appear key={file.name + at} from="small">
              <Press
                style={s.file}
                onPress={() => onDropFile?.(at)}
                accessibilityLabel={tr(`Remove ${file.name}`, `移除 ${file.name}`)}
              >
                <Icon name="Paperclip" size={14} color={theme.textSecondary} />
                <Text style={s.fileName} numberOfLines={1}>
                  {file.name}
                </Text>
                <Icon name="X" size={14} color={theme.textMuted} />
              </Press>
            </Appear>
          ))}
        </View>
      )}
      <TextInput
        style={[s.input, tall ? s.tall : { marginLeft: onAttach || onOptions ? (onOptions ? 88 : 44) : 6 }]}
        value={text}
        onChangeText={onText}
        onContentSizeChange={(event) => {
          if (!tall && event.nativeEvent.contentSize.height > 46) {
            setWrapped(text.length)
          }
        }}
        placeholder={listening ? tr('Listening…', '正在听…') : hint}
        placeholderTextColor={theme.textMuted}
        multiline
        {...input}
      />
      <View style={s.start}>
        {onAttach && <Round icon="Plus" label={tr('Add', '添加')} onPress={onAttach} />}
        {onOptions && (
          <Round icon="SlidersHorizontal" label={tr('Model and effort', '模型与强度')} onPress={onOptions} />
        )}
      </View>
      <Appear key={kind} from="small" style={s.end}>
        {action}
      </Appear>
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    box: {
      marginHorizontal: 16,
      marginTop: 6,
      padding: 5,
      borderRadius: 25,
      backgroundColor: t.composerSurface,
      borderWidth: 1,
      borderColor: t.glassRim
    },
    start: { position: 'absolute', left: 5, bottom: 5, flexDirection: 'row', gap: 6 },
    end: { position: 'absolute', right: 5, bottom: 5 },
    round: {
      width: 38,
      height: 38,
      borderRadius: 19,
      alignItems: 'center',
      justifyContent: 'center',
      backgroundColor: t.composerControl
    },
    send: { backgroundColor: t.actionFill },
    stop: { backgroundColor: t.surfaceBright },
    square: { width: 13, height: 13, borderRadius: 3, backgroundColor: t.onCreateActionFill },
    input: {
      minHeight: 38,
      maxHeight: 126,
      marginRight: 44,
      paddingHorizontal: 6,
      paddingTop: 8,
      paddingBottom: 8,
      fontSize: 16,
      lineHeight: 22,
      color: t.textPrimary
    },
    tall: { marginLeft: 6, marginRight: 6, marginBottom: 42 },
    files: { flexDirection: 'row', flexWrap: 'wrap', gap: 6, padding: 4, paddingBottom: 8 },
    file: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 6,
      maxWidth: 220,
      height: 32,
      paddingHorizontal: 10,
      borderRadius: 16,
      backgroundColor: t.composerControl
    },
    fileName: { flexShrink: 1, fontSize: 13, color: t.textPrimary }
  })
