import { useState } from 'react'
import { StyleSheet, Text, TextInput, View } from 'react-native'
import { useComputer } from '../desk/desks'
import { tr } from '../i18n'
import { nav, type PageProps } from '../nav'
import { useStyles, useTheme, type Theme } from '../theme'
import { Mascot } from '../ui/avatar'
import { Button, Press } from '../ui/basics'
import { MASCOTS } from '../ui/mascots'
import { Page } from '../ui/page'
import { said, toast } from '../ui/sheet'

export function BotForm({ route }: PageProps<'BotForm'>) {
  const s = useStyles(make)
  const theme = useTheme()
  const computer = useComputer(route.params.computer)
  const bot = computer?.home?.bots.find((b) => b.id === route.params.bot)
  const [name, setName] = useState(bot?.name ?? '')
  const [prompt, setPrompt] = useState(bot?.prompt ?? '')
  // Only sent if one is picked: the bot may have a picture of the user's own.
  const [mascot, setMascot] = useState<string | undefined>(bot ? undefined : 'A1')
  const [busy, setBusy] = useState(false)
  const shown = mascot ?? (bot?.photo ? undefined : bot?.mascot)

  const save = async (): Promise<void> => {
    setBusy(true)
    try {
      await computer!.ask('bot.save', { id: bot?.id, name: name.trim(), prompt, mascot })
      nav.goBack()
    } catch (error) {
      setBusy(false)
      toast(said(error))
    }
  }
  return (
    <Page title={bot ? tr('Edit bot', '编辑机器人') : tr('New bot', '新机器人')}>
      <Text style={s.head}>{tr('Name', '名字')}</Text>
      <TextInput style={s.field} value={name} onChangeText={setName} autoFocus={!bot} maxLength={40} />
      <Text style={s.head}>{tr('Face', '头像')}</Text>
      <View style={s.faces}>
        {Object.keys(MASCOTS).map((id) => (
          <Press
            key={id}
            style={[s.face, shown === id && { borderColor: theme.actionFill }]}
            onPress={() => setMascot(id)}
            accessibilityLabel={id}
            accessibilityState={{ selected: shown === id }}
          >
            <Mascot name={id} size={44} />
          </Press>
        ))}
      </View>
      {bot?.photo && !mascot && (
        <Text style={s.note}>{tr('It has a picture of its own now.', '它现在用的是自定义图片。')}</Text>
      )}
      <Text style={s.head}>{tr('Instructions', '基础提示词')}</Text>
      <TextInput
        style={[s.field, s.long]}
        value={prompt}
        onChangeText={setPrompt}
        multiline
        placeholder={tr('What it looks after, and how (optional)', '它负责什么、怎么做（可选）')}
        placeholderTextColor={theme.textMuted}
      />
      <Button
        label={bot ? tr('Save', '保存') : tr('Create', '创建')}
        disabled={busy || !name.trim() || computer?.reach !== 'online'}
        style={s.save}
        onPress={() => void save()}
      />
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
    long: { minHeight: 120, maxHeight: 260, textAlignVertical: 'top' },
    faces: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
    face: { padding: 3, borderRadius: 28, borderWidth: 2, borderColor: 'transparent' },
    note: { margin: 8, fontSize: 13, color: t.textSecondary },
    save: { marginTop: 24 }
  })
