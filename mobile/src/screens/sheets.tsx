import { useState } from 'react'
import { StyleSheet, Text, TextInput, View } from 'react-native'
import type { Computer } from '../desk/computer'
import { useComputers } from '../desk/desks'
import { waits } from '../desk/look'
import { agentName, tr } from '../i18n'
import { go } from '../nav'
import { toggled } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { Waits } from '../ui/avatar'
import { Button, Pills } from '../ui/basics'
import { Icon } from '../ui/icon'
import { Card, Item } from '../ui/list'
import { closeSheet, openSheet, said, toast } from '../ui/sheet'

export const nameOf = (computer: Computer): string =>
  computer.home?.computer.replace(/\.local$/, '') || tr('New computer', '新电脑')

export function reachText(computer: Computer): string {
  switch (computer.reach) {
    case 'online':
      return computer.home?.online === false
        ? tr('herdr-core is not running', 'herdr-core 没有运行')
        : tr('Connected', '已连接')
    case 'connecting':
      return tr('Connecting…', '正在连接…')
    case 'offline':
      return tr('Offline', '离线')
    case 'over':
      return tr('Pairing ended', '配对已失效')
  }
}

/** Picks whose work the home page shows. */
export function ScopeSheet({ only, onPick }: { only?: string; onPick: (id?: string) => void }) {
  const theme = useTheme()
  const computers = useComputers()
  const pick = (id?: string): void => {
    onPick(id)
    closeSheet()
  }
  const end = (on: boolean, asks: boolean) => (
    <>
      {asks && <Waits />}
      {on && <Icon name="Check" size={18} color={theme.actionText} />}
    </>
  )
  const online = computers.filter((computer) => computer.reach === 'online').length
  return (
    <Card lines>
      <Item
        icon="MonitorSmartphone"
        title={tr('All computers', '所有电脑')}
        detail={tr(`${online} connected`, `${online} 台在线`)}
        chevron={false}
        end={end(!only, computers.some(waits))}
        onPress={() => pick()}
      />
      {computers.map((computer) => (
        <Item
          key={computer.id}
          icon="Laptop"
          title={nameOf(computer)}
          detail={reachText(computer)}
          chevron={false}
          end={end(only === computer.id, waits(computer))}
          onPress={() => pick(computer.id)}
        />
      ))}
    </Card>
  )
}

/** Asks before something is done that can't be taken back. */
export function confirm(title: string, text: string, action: string, act: () => Promise<unknown>): void {
  openSheet(title, <Confirm text={text} action={action} act={act} />)
}

function Confirm({ text, action, act }: { text: string; action: string; act: () => Promise<unknown> }) {
  const s = useStyles(make)
  const [busy, setBusy] = useState(false)
  const run = async (): Promise<void> => {
    setBusy(true)
    try {
      await act()
      closeSheet()
    } catch (error) {
      setBusy(false)
      toast(said(error))
    }
  }
  return (
    <>
      <Text style={s.text}>{text}</Text>
      <View style={s.pair}>
        <Button label={tr('Cancel', '取消')} quiet style={s.half} onPress={closeSheet} />
        <Button label={action} quiet danger style={s.half} disabled={busy} onPress={() => void run()} />
      </View>
    </>
  )
}

/** What a new thing can be. */
export function NewSheet({ only }: { only?: string }) {
  const computers = useComputers().filter((computer) => computer.reach === 'online')
  const first = computers.find((computer) => computer.id === only) ?? computers[0]
  if (!first) {
    return <NoComputer />
  }
  return (
    <Card lines>
      <Item
        icon="MessageSquare"
        title={tr('Session', '会话')}
        detail={tr('Say what to do, pick a computer and an agent', '说要做什么，选电脑和智能体')}
        onPress={() => openBegin(first.id)}
      />
      <Item
        icon="Bot"
        title={tr('Bot', '机器人')}
        detail={tr('Looks after one kind of work and has its own sessions', '长期负责一类事，自己管会话')}
        onPress={() => {
          closeSheet()
          go('BotForm', { computer: first.id })
        }}
      />
      {!!first.home?.bots.length && (
        <Item
          icon="Users"
          title={tr('Topic', '话题')}
          detail={tr('A bot leads it, and others work on it together', '由一个机器人带队，拉别人一起做')}
          onPress={() => openTopicForm(first.id)}
        />
      )}
    </Card>
  )
}

function NoComputer() {
  const s = useStyles(make)
  const none = useComputers().length === 0
  return (
    <>
      <Text style={s.text}>
        {none
          ? tr('Pair a computer first.', '先配对一台电脑。')
          : tr('No computer is connected right now.', '现在没有连上的电脑。')}
      </Text>
      {none && (
        <Button
          label={tr('Pair a computer', '配对电脑')}
          onPress={() => {
            closeSheet()
            go('Pair', undefined)
          }}
        />
      )}
    </>
  )
}

export function openBegin(computer?: string, bot?: string): void {
  openSheet(tr('New session', '新会话'), <BeginSheet computer={computer} bot={bot} />)
}

/** Asks for a line of text. `empty` says what it means to leave it so, if that is possible. */
export function openName(title: string, now: string, empty: string | undefined, save: (name: string) => Promise<unknown>): void {
  openSheet(title, <NameSheet now={now} empty={empty} save={save} />)
}

function NameSheet({ now, empty, save }: { now: string; empty?: string; save: (name: string) => Promise<unknown> }) {
  const s = useStyles(make)
  const theme = useTheme()
  const [name, setName] = useState(now)
  const [busy, setBusy] = useState(false)
  const run = async (): Promise<void> => {
    setBusy(true)
    try {
      await save(name.trim())
      closeSheet()
    } catch (error) {
      setBusy(false)
      toast(said(error))
    }
  }
  return (
    <>
      <TextInput
        style={s.field}
        value={name}
        onChangeText={setName}
        placeholder={empty}
        placeholderTextColor={theme.textMuted}
        autoFocus
        selectTextOnFocus
        maxLength={80}
        returnKeyType="done"
        onSubmitEditing={() => void run()}
      />
      <Button
        label={tr('Save', '保存')}
        disabled={busy || (!name.trim() && empty === undefined)}
        style={s.wide}
        onPress={() => void run()}
      />
    </>
  )
}

export function openTopicForm(computer: string, lead?: string): void {
  openSheet(tr('New topic', '新话题'), <TopicSheet computer={computer} lead={lead} />)
}

/** A topic: what it is about, the bot that leads it, and who else is in it. */
function TopicSheet({ computer: wanted, lead: first }: { computer: string; lead?: string }) {
  const s = useStyles(make)
  const theme = useTheme()
  const computers = useComputers().filter((c) => c.reach === 'online' && c.home?.bots.length)
  const [picked, setPicked] = useState(wanted)
  const computer = computers.find((c) => c.id === picked) ?? computers[0]
  const home = computer?.home
  const [title, setTitle] = useState('')
  const [chosen, setLead] = useState(first)
  const [others, setOthers] = useState<string[]>([])
  const [folder, setFolder] = useState('')
  const [busy, setBusy] = useState(false)
  if (!computer || !home) {
    return <NoComputer />
  }
  const lead = home.bots.find((bot) => bot.id === chosen) ?? home.bots[0]!
  const at = home.folders.includes(folder) ? folder : (home.folders[0] ?? '')
  // Bots and agents may be called the same.
  const guests = [
    ...home.bots.filter((bot) => bot !== lead).map((bot) => ({ value: `bot:${bot.id}`, label: bot.name })),
    ...home.agents.map((agent) => ({ value: `agent:${agent}`, label: agentName(agent) }))
  ]
  const of = (kind: string): string[] =>
    guests
      .filter(({ value }) => others.includes(value) && value.startsWith(kind))
      .map(({ value }) => value.slice(kind.length))

  const start = async (): Promise<void> => {
    setBusy(true)
    try {
      const { topic } = await computer.ask<{ topic: string }>('topic.create', {
        title: title.trim(),
        folder: at,
        bots: [lead.id, ...of('bot:')],
        agents: of('agent:')
      })
      closeSheet()
      go('Topic', { computer: computer.id, topic })
    } catch (error) {
      setBusy(false)
      toast(said(error))
    }
  }
  return (
    <>
      <TextInput
        style={s.field}
        value={title}
        onChangeText={setTitle}
        placeholder={tr('What is it about?', '要商量什么？')}
        placeholderTextColor={theme.textMuted}
        maxLength={80}
      />
      {computers.length > 1 && (
        <>
          <Text style={s.head}>{tr('Computer', '哪台电脑')}</Text>
          <Pills items={computers.map((c) => ({ value: c.id, label: nameOf(c) }))} value={computer.id} onPick={setPicked} />
        </>
      )}
      <Text style={s.head}>{tr('Led by', '谁带队')}</Text>
      <Pills items={home.bots.map((bot) => ({ value: bot.id, label: bot.name }))} value={lead.id} onPick={setLead} />
      <Text style={s.head}>{tr('With', '还有谁')}</Text>
      <Pills items={guests} value={others} onPick={(id) => setOthers(toggled(others, id))} />
      {home.folders.length > 1 && (
        <>
          <Text style={s.head}>{tr('Folder', '文件夹')}</Text>
          <Pills items={home.folders.map((f) => ({ value: f, label: nameIn(f) }))} value={at} onPick={setFolder} />
        </>
      )}
      <Button
        label={tr('Start', '开始')}
        disabled={busy || !title.trim()}
        style={s.wide}
        onPress={() => void start()}
      />
    </>
  )
}

/** The last part of a path. */
const nameIn = (path: string): string => path.split('/').filter(Boolean).at(-1) ?? path

const NOBODY = ''

function BeginSheet({ computer: wanted, bot: owner }: { computer?: string; bot?: string }) {
  const s = useStyles(make)
  const theme = useTheme()
  const computers = useComputers().filter((computer) => computer.reach === 'online' && computer.home)
  const [picked, setPicked] = useState(wanted)
  const computer = computers.find((c) => c.id === picked) ?? computers[0]
  const home = computer?.home
  const [task, setTask] = useState('')
  const [agent, setAgent] = useState('')
  const [folder, setFolder] = useState('')
  const [bot, setBot] = useState(owner ?? NOBODY)
  const [busy, setBusy] = useState(false)
  if (!computer || !home) {
    return <NoComputer />
  }
  const agents = home.agents
  const chosen = agents.includes(agent) ? agent : (agents[0] ?? 'omp')
  const folders = home.folders
  const at = folders.includes(folder) ? folder : (folders[0] ?? '')

  const begin = async (): Promise<void> => {
    setBusy(true)
    try {
      const { session } = await computer.ask<{ session: string }>('start', {
        agent: chosen,
        folder: at,
        task: task.trim(),
        ...(bot ? { bot } : {})
      })
      closeSheet()
      go('Chat', { computer: computer.id, session })
    } catch (error) {
      setBusy(false)
      toast(said(error))
    }
  }
  return (
    <>
      <TextInput
        style={s.field}
        value={task}
        onChangeText={setTask}
        placeholder={tr('What is to be done?', '要做什么？')}
        placeholderTextColor={theme.textMuted}
        multiline
      />
      {computers.length > 1 && (
        <>
          <Text style={s.head}>{tr('Computer', '哪台电脑')}</Text>
          <Pills
            items={computers.map((c) => ({ value: c.id, label: nameOf(c) }))}
            value={computer.id}
            onPick={(id) => {
              setPicked(id)
              setBot(NOBODY)
            }}
          />
        </>
      )}
      <Text style={s.head}>{tr('Agent', '智能体')}</Text>
      <Pills
        items={agents.map((a) => ({ value: a, label: agentName(a) }))}
        value={chosen}
        onPick={setAgent}
      />
      {folders.length > 1 && (
        <>
          <Text style={s.head}>{tr('Folder', '文件夹')}</Text>
          <Pills
            items={folders.map((f) => ({ value: f, label: nameIn(f) }))}
            value={at}
            onPick={setFolder}
          />
        </>
      )}
      {home.bots.length > 0 && (
        <>
          <Text style={s.head}>{tr('Belongs to', '归谁管')}</Text>
          <Pills
            items={[
              { value: NOBODY, label: tr('No bot', '不归机器人') },
              ...home.bots.map((b) => ({ value: b.id, label: b.name }))
            ]}
            value={bot}
            onPick={setBot}
          />
        </>
      )}
      <Button
        label={busy ? tr('Starting…', '正在启动…') : tr('Start', '开始')}
        disabled={busy || !task.trim()}
        style={s.wide}
        onPress={() => void begin()}
      />
    </>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    text: { margin: 10, marginBottom: 18, fontSize: 15, lineHeight: 22, color: t.textPrimary },
    pair: { flexDirection: 'row', gap: 10 },
    half: { flex: 1 },
    field: {
      minHeight: 50,
      maxHeight: 140,
      paddingHorizontal: 15,
      paddingVertical: 13,
      borderRadius: 16,
      borderWidth: 1,
      borderColor: t.floatingCardBorder,
      backgroundColor: t.sheetGroup,
      fontSize: 16,
      color: t.textPrimary
    },
    head: {
      marginTop: 16,
      marginBottom: 8,
      marginHorizontal: 8,
      fontSize: 13,
      fontWeight: '500',
      color: t.textSecondary
    },
    wide: { marginTop: 20 }
  })
