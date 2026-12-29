import * as Haptics from 'expo-haptics'
import { useState } from 'react'
import { ScrollView, StyleSheet, Text, View } from 'react-native'
import type { Prompt } from '../desk/types'
import { tr } from '../i18n'
import { useStyles, useTheme, type Theme } from '../theme'
import { Button, Press } from '../ui/basics'
import { Icon } from '../ui/icon'
import { Code } from '../ui/markdown'
import { said, toast } from '../ui/sheet'

export type Answer = { option: number } | { answer: 'submit' | 'cancel' }

const REFUSES = /^(no\b|deny|reject|refuse|拒绝|不)/i

/** Without the mark a terminal draws before what can be chosen. */
const plain = (label: string): string => label.replace(/^[○◯◉●◌]\s*/, '')

/** What a session asks, and the answers it takes. */
export function PromptCard({
  prompt,
  answer
}: {
  prompt: Prompt
  answer: (answer: Answer) => Promise<{ taken: boolean }>
}) {
  const s = useStyles(make)
  const theme = useTheme()
  const [busy, setBusy] = useState(false)
  const give = async (given: Answer): Promise<void> => {
    setBusy(true)
    void Haptics.selectionAsync()
    let pause = 0
    try {
      const { taken } = await answer(given)
      if (!taken) {
        toast(tr('It asks something else by now', '它问的已经变了，请再看一眼'))
      } else if (!prompt.submit) {
        // Until the next question is here, a second tap would answer that.
        pause = 1200
      }
    } catch (error) {
      toast(said(error))
    }
    setTimeout(() => setBusy(false), pause)
  }
  const { options } = prompt
  // Yes and no lie side by side, as nothing has to be read.
  const short =
    !prompt.submit && options.length === 2 && options.every((o) => o.label.length < 14 && !o.detail)
  return (
    <View style={s.card}>
      <ScrollView style={s.about} keyboardShouldPersistTaps="handled" nestedScrollEnabled>
        <Text style={s.title}>{prompt.question || prompt.title}</Text>
        {!!prompt.command && <Code text={prompt.command} most={140} />}
        {prompt.details.length > 0 && <Text style={s.details}>{prompt.details.join('\n')}</Text>}
        {!short &&
          options.map((option, at) => (
            <Press
              key={at}
              style={s.choice}
              disabled={busy}
              onPress={() => void give({ option: at })}
              accessibilityState={option.checked === null ? undefined : { checked: option.checked }}
            >
              {option.checked === null ? (
                <Text style={s.number}>{at + 1}</Text>
              ) : (
                <View style={[s.box, option.checked && s.boxOn]}>
                  {option.checked && <Icon name="Check" size={13} color={theme.onActionFill} weight={2.5} />}
                </View>
              )}
              <View style={s.grow}>
                <Text style={[s.label, REFUSES.test(option.label) && s.no]}>{plain(option.label)}</Text>
                {!!option.detail && <Text style={s.detail}>{option.detail}</Text>}
              </View>
            </Press>
          ))}
      </ScrollView>
      {short && (
        <View style={s.pair}>
          {[...options.entries()]
            .sort(([, a], [, b]) => Number(REFUSES.test(b.label)) - Number(REFUSES.test(a.label)))
            .map(([at, option]) => {
              const no = REFUSES.test(option.label)
              return (
                <Button
                  key={at}
                  label={option.label}
                  quiet={no}
                  danger={no}
                  disabled={busy}
                  style={s.grow}
                  onPress={() => void give({ option: at })}
                />
              )
            })}
        </View>
      )}
      {prompt.submit && (
        <Button label={tr('Submit', '提交')} disabled={busy} style={s.submit} onPress={() => void give({ answer: 'submit' })} />
      )}
      {prompt.cancel && !options.some((option) => REFUSES.test(option.label)) && (
        <Press style={s.cancel} disabled={busy} onPress={() => void give({ answer: 'cancel' })}>
          <Text style={s.cancelText}>{tr('Cancel', '取消')}</Text>
        </Press>
      )}
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    card: {
      marginHorizontal: 16,
      marginBottom: 4,
      padding: 14,
      borderRadius: 24,
      borderWidth: 1,
      borderColor: t.answerCardBorder,
      backgroundColor: t.answerCardSurface
    },
    about: { maxHeight: 340, flexGrow: 0 },
    title: { fontSize: 16, lineHeight: 22, fontWeight: '600', color: t.textPrimary },
    details: { marginTop: 6, fontSize: 13.5, lineHeight: 19, color: t.answerCardTextSecondary },
    choice: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 12,
      minHeight: 46,
      marginTop: 8,
      paddingHorizontal: 14,
      paddingVertical: 9,
      borderRadius: 14,
      backgroundColor: t.answerCardRow
    },
    number: { width: 12, fontSize: 13, color: t.textMuted },
    box: {
      width: 20,
      height: 20,
      borderRadius: 6,
      borderWidth: 1.5,
      borderColor: t.textMuted,
      alignItems: 'center',
      justifyContent: 'center'
    },
    boxOn: { backgroundColor: t.actionFill, borderColor: t.actionFill },
    label: { fontSize: 15, lineHeight: 20, color: t.textPrimary },
    no: { color: t.answerCardDestructiveText },
    detail: { marginTop: 1, fontSize: 13, lineHeight: 18, color: t.answerCardTextSecondary },
    pair: { flexDirection: 'row', gap: 10, marginTop: 12 },
    submit: { marginTop: 12 },
    cancel: { alignItems: 'center', paddingTop: 12 },
    cancelText: { fontSize: 14, lineHeight: 19, color: t.answerCardTextSecondary }
  })
