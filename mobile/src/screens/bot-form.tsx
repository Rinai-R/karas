import { useRef, useState } from 'react'
import {
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
  type ScrollViewInstance,
  type TextInputProps
} from 'react-native'
import { useFocusedInputHandler } from 'react-native-keyboard-controller'
import { useSharedValue } from 'react-native-reanimated'
import { saveBot, type BotChanges } from '../desk/bots'
import { useComputer } from '../desk/desks'
import { tr } from '../i18n'
import { nav, type PageProps } from '../nav'
import { useStyles, useTheme, type Theme } from '../theme'
import { Mascot } from '../ui/avatar'
import { Button, Press } from '../ui/basics'
import { MASCOTS } from '../ui/mascots'
import { Page } from '../ui/page'
import { said, toast } from '../ui/sheet'

/** What a page changes of a bot, or of a new one without `id`. The rest is as the computer has it. */
function useForm(at: string, id?: string, first: BotChanges = {}) {
  const computer = useComputer(at)
  const bot = computer?.home?.bots.find((b) => b.id === id)
  const [changes, setChanges] = useState(first)
  const [busy, setBusy] = useState(false)
  const { name = '', prompt = '' } = { ...bot, ...changes }
  return {
    bot,
    name,
    prompt,
    picked: changes.mascot,
    ready: !busy && !!name.trim() && computer?.reach === 'online',
    change: (next: BotChanges): void => setChanges((had) => ({ ...had, ...next })),
    save: async (): Promise<void> => {
      setBusy(true)
      try {
        await saveBot(computer!, id, changes)
        nav.goBack()
      } catch (error) {
        setBusy(false)
        toast(said(error))
      }
    }
  }
}

type Form = ReturnType<typeof useForm>

function NameAndFace({ form }: { form: Form }) {
  const s = useStyles(make)
  const theme = useTheme()
  const { bot, name, picked, change } = form
  const shown = picked ?? (bot?.photo ? undefined : bot?.mascot)
  return (
    <>
      <Text style={s.head}>{tr('Name', '名字')}</Text>
      <TextInput
        style={s.field}
        value={name}
        onChangeText={(next) => change({ name: next })}
        autoFocus={!bot}
        maxLength={40}
      />
      <Text style={s.head}>{tr('Face', '头像')}</Text>
      <View style={s.faces}>
        {Object.keys(MASCOTS).map((id) => (
          <Press
            key={id}
            style={[s.face, shown === id && { borderColor: theme.actionFill }]}
            onPress={() => change({ mascot: id })}
            accessibilityLabel={id}
            accessibilityState={{ selected: shown === id }}
          >
            <Mascot name={id} size={44} />
          </Press>
        ))}
      </View>
      {bot?.photo && !picked && (
        <Text style={s.note}>{tr('It has a picture of its own now.', '它现在用的是自定义图片。')}</Text>
      )}
    </>
  )
}

function Instructions({ form, ...props }: { form: Form } & Pick<TextInputProps, 'style' | 'scrollEnabled'>) {
  const theme = useTheme()
  return (
    <TextInput
      {...props}
      value={form.prompt}
      onChangeText={(next) => form.change({ prompt: next })}
      multiline
      accessibilityLabel={tr('Instructions', '基础提示词')}
      placeholder={tr('What it looks after, and how (optional)', '它负责什么、怎么做（可选）')}
      placeholderTextColor={theme.textMuted}
    />
  )
}

/** The instructions on all the height there is. On Android a field that scrolls itself opens at its
 * end and takes a drag for a tap, so what is around it scrolls. */
function WholeInstructions({ form }: { form: Form }) {
  const s = useStyles(make)
  const view = useRef<ScrollViewInstance>(null)
  const top = useRef(0)
  const caret = useSharedValue(0)
  useFocusedInputHandler(
    {
      onSelectionChange: ({ selection }) => {
        'worklet'
        caret.value = selection.end.y
      }
    },
    []
  )
  return (
    <ScrollView
      ref={view}
      style={s.whole}
      contentContainerStyle={s.grow}
      keyboardShouldPersistTaps="handled"
      scrollEventThrottle={16}
      onScroll={(event) => {
        top.current = event.nativeEvent.contentOffset.y
      }}
      onLayout={(event) => {
        // The keyboard takes from the height, and may come up over the line that was tapped.
        const hidden = caret.value + 16 - event.nativeEvent.layout.height
        if (hidden > top.current) {
          view.current?.scrollTo({ y: hidden, animated: false })
        }
      }}
    >
      <Instructions form={form} style={s.text} scrollEnabled={false} />
    </ScrollView>
  )
}

function Save({ form, label = tr('Save', '保存') }: { form: Form; label?: string }) {
  const s = useStyles(make)
  return <Button label={label} disabled={!form.ready} style={s.save} onPress={() => void form.save()} />
}

export function NewBotPage({ route }: PageProps<'NewBot'>) {
  const s = useStyles(make)
  const form = useForm(route.params.computer, undefined, { mascot: 'A1' })
  return (
    <Page title={tr('New bot', '新机器人')}>
      <NameAndFace form={form} />
      <Text style={s.head}>{tr('Instructions', '基础提示词')}</Text>
      <Instructions form={form} style={[s.field, s.some]} />
      <Save form={form} label={tr('Create', '创建')} />
    </Page>
  )
}

export function BotNamePage({ route }: PageProps<'BotName'>) {
  const form = useForm(route.params.computer, route.params.bot)
  return (
    <Page title={tr('Name and face', '名字和头像')}>
      {form.bot && (
        <>
          <NameAndFace form={form} />
          <Save form={form} />
        </>
      )}
    </Page>
  )
}

export function BotPromptPage({ route }: PageProps<'BotPrompt'>) {
  const form = useForm(route.params.computer, route.params.bot)
  return (
    <Page title={tr('Instructions', '基础提示词')} fill>
      {form.bot && (
        <>
          <WholeInstructions form={form} />
          <Save form={form} />
        </>
      )}
    </Page>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    head: { marginTop: 18, marginBottom: 8, marginHorizontal: 8, fontSize: 13, fontWeight: '500', color: t.textSecondary },
    field: {
      minHeight: 50,
      paddingHorizontal: 15,
      paddingVertical: 13,
      borderRadius: 16,
      borderWidth: 1,
      borderColor: t.floatingCardBorder,
      backgroundColor: t.sheetGroup,
      fontSize: 16,
      color: t.textPrimary
    },
    some: { minHeight: 120, maxHeight: 260, textAlignVertical: 'top' },
    whole: {
      flex: 1,
      marginTop: 8,
      borderRadius: 16,
      borderWidth: 1,
      borderColor: t.floatingCardBorder,
      backgroundColor: t.sheetGroup
    },
    grow: { flexGrow: 1 },
    text: {
      flexGrow: 1,
      paddingHorizontal: 15,
      paddingVertical: 13,
      fontSize: 16,
      color: t.textPrimary,
      textAlignVertical: 'top'
    },
    faces: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
    face: { padding: 3, borderRadius: 28, borderWidth: 2, borderColor: 'transparent' },
    note: { margin: 8, fontSize: 13, color: t.textSecondary },
    save: { marginTop: 24 }
  })
