import * as Haptics from 'expo-haptics'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import type { Computer, Following } from '../desk/computer'
import { useComputer } from '../desk/desks'
import { pickFiles, pickPhotos, type Picked } from '../desk/files'
import { blocks, merge, turns, type Items } from '../desk/items'
import { asksOf, askText, stateText, titleOf } from '../desk/look'
import type { PageLink } from '../desk/page-link'
import { forgetMessage, onRefused, sendAgain, sendMessage, settle, useLeaving, type Carried } from '../desk/outbox'
import type { ChatNews, Models, Prompt, Queued, Sender, Session } from '../desk/types'
import { tr } from '../i18n'
import { go, nav, type PageProps } from '../nav'
import { useSettings } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { AgentIcon, BotFace } from '../ui/avatar'
import { Button, Pills, Press } from '../ui/basics'
import { Composer, useDraft } from '../ui/composer'
import { Conversation } from '../ui/conversation'
import { Icon } from '../ui/icon'
import { Card, Item } from '../ui/list'
import { PageContext } from '../ui/markdown'
import { Appear, Fold, Spinner } from '../ui/motion'
import { Back, Bar } from '../ui/page'
import { openSession } from '../ui/rows'
import { closeSheet, openSheet, said, toast } from '../ui/sheet'
import { useWriting } from '../ui/written'
import { BlockView, Working } from './chat-items'
import { openPage, openPages } from './pages'
import { PromptCard } from './prompt-card'
import { LeavingMessage, QueueBar, QueuedMessage, type QueueAct } from './queue'
import { confirm, nameOf, openName } from './sheets'

const STEP = 80
/** The computer tells of no more than that. */
const MOST = 2000

/** How often a phone says that it still changes a message, which the computer holds for a minute. */
const HOLD_EVERY = 20_000

/** A queued message that is being changed. */
type Change = { id: string; text: string; files: Carried[] }

/** A conversation as it goes on. */
function useChat(computer: Computer | undefined, session: string) {
  const [news, setNews] = useState<ChatNews>()
  const [items, setItems] = useState<Items>()
  const [over, setOver] = useState('')
  const limit = useRef(STEP)
  const following = useRef<Following>(undefined)
  const known = useRef(new Set<string>())
  useEffect(() => {
    if (!computer) {
      return
    }
    let empty = false
    following.current = computer.follow<ChatNews>(
      'chat',
      () => ({ session, limit: limit.current }),
      (next) => {
        setOver('')
        setNews(next)
        if (next.items) {
          const { items: more } = next
          // All of it, as when it is opened, and not what comes in while one looks.
          if (more.from <= more.start && !empty) {
            more.items.forEach((item) => known.current.add(item.id))
          }
          empty = more.start + more.items.length === 0
          setItems((had) => merge(had, more))
        }
      },
      setOver
    )
    return () => following.current?.close()
  }, [computer, session])
  const older = useCallback((twice = false) => {
    // Otherwise it was asked for already.
    if (items && items.start > 0 && items.items.length >= limit.current && limit.current < MOST) {
      limit.current = Math.min(MOST, items.items.length + (twice ? items.items.length : STEP))
      following.current?.say({ limit: limit.current })
    }
  }, [items])
  // As text, so that messages aren't drawn anew with all other news.
  const told = JSON.stringify(news?.senders ?? {})
  const senders = useMemo<Record<string, Sender>>(() => JSON.parse(told), [told])
  return { news, items, over, older, known: known.current, senders }
}

function Options({ computer, session, settings }: {
  computer: Computer
  session: string
  settings: ChatNews['settings']
}) {
  const s = useStyles(make)
  const theme = useTheme()
  const [models, setModels] = useState<Models>()
  const [trouble, setTrouble] = useState('')
  useEffect(() => {
    computer.ask<Models>('models', { session }).then(setModels, (error: unknown) => setTrouble(said(error)))
  }, [computer, session])
  if (!models) {
    return trouble ? <Text style={s.note}>{trouble}</Text> : <View style={s.loading}><Spinner size={22} /></View>
  }
  const set = async (what: 'model' | 'effort', to: string): Promise<void> => {
    closeSheet()
    try {
      await computer.ask(what, { session, to })
    } catch (error) {
      toast(said(error))
    }
  }
  const current = models.models.find((model) => model.id === settings?.model)
  const efforts = current?.efforts.length ? current.efforts : models.efforts
  const listed = current ? [current, ...models.models.filter((model) => model !== current)] : models.models
  return (
    <>
      {efforts.length > 0 && (
        <>
          <Text style={s.head}>{tr('Effort', '思考强度')}</Text>
          <Pills
            items={efforts.map((effort) => ({ value: effort, label: effort }))}
            value={settings?.effort ?? ''}
            onPick={(effort) => void set('effort', effort)}
          />
        </>
      )}
      <Text style={s.head}>{tr('Model', '模型')}</Text>
      <Card lines="text">
        {listed.map((model) => (
          <Press key={model.id} style={s.model} lights onPress={() => void set('model', model.id)}>
            <View style={s.grow}>
              <Text style={s.modelName} numberOfLines={1}>{model.name}</Text>
              {!!model.group && <Text style={s.modelGroup} numberOfLines={1}>{model.group}</Text>}
            </View>
            {model.id === settings?.model && <Icon name="Check" size={18} color={theme.actionText} />}
          </Press>
        ))}
      </Card>
    </>
  )
}

/** Who looks after a session. */
function Owner({ computer, session }: { computer: Computer; session: Session }) {
  const theme = useTheme()
  const give = async (bot: string | null): Promise<void> => {
    closeSheet()
    try {
      await computer.ask('assign', { session: session.id, bot })
    } catch (error) {
      toast(said(error))
    }
  }
  const check = <Icon name="Check" size={18} color={theme.actionText} />
  return (
    <Card lines>
      <Item
        icon="X"
        title={tr('No bot', '不归机器人')}
        chevron={false}
        end={!session.bot && check}
        onPress={() => void give(null)}
      />
      {computer.home?.bots.map((bot) => (
        <Item
          key={bot.id}
          face={<BotFace computer={computer} bot={bot} />}
          title={bot.name}
          chevron={false}
          end={session.bot === bot.id && check}
          onPress={() => void give(bot.id)}
        />
      ))}
    </Card>
  )
}

function About({ computer, session, branch }: { computer: Computer; session: Session; branch?: string }) {
  const owner = computer.home?.bots.find((bot) => bot.id === session.bot)
  return (
    <Card lines>
      <Item icon="Folder" title={session.folder.split('/').at(-1) || '/'} detail={branch ? `${session.folder} · ${branch}` : session.folder} />
      <Item
        icon="Laptop"
        title={nameOf(computer)}
        onPress={() => {
          closeSheet()
          go('Computer', { computer: computer.id })
        }}
      />
      <Item
        icon="Globe"
        title={tr('Open a page', '打开页面')}
        detail={tr('localhost and HTML files of this session', '这个会话的 localhost 和 HTML 文件')}
        onPress={() => openPages(computer, session)}
      />
      <Item
        icon="Pencil"
        title={tr('Rename', '改名字')}
        onPress={() =>
          openName(
            tr('Rename', '改名字'),
            titleOf(session),
            tr('Named by its agent', '留空就由智能体自己起名'),
            (name) => computer.ask('rename', { session: session.id, name })
          )
        }
      />
      {!!computer.home?.bots.length && (
        <Item
          icon="Bot"
          title={owner ? tr('Give to another bot', '换个机器人管') : tr('Give to a bot', '交给机器人')}
          end={owner?.name}
          onPress={() => openSheet(tr('Belongs to', '归谁管'), <Owner computer={computer} session={session} />)}
        />
      )}
      <Item
        icon="Trash2"
        title={tr('Close session', '关闭会话')}
        danger
        onPress={() =>
          confirm(
            tr('Close this session?', '关闭这个会话？'),
            session.state === 'working'
              ? tr('It is still working, and stops.', '它还在工作，关闭后会停下。')
              : tr('Its agent quits. The conversation stays on the computer.', '智能体会退出，对话记录仍留在电脑上。'),
            tr('Close', '关闭'),
            async () => {
              await computer.ask('close', { session: session.id })
              nav.goBack()
            }
          )
        }
      />
    </Card>
  )
}

export function ChatPage({ route, navigation }: PageProps<'Chat'>) {
  const s = useStyles(make)
  const theme = useTheme()
  const { computer: at, session: id } = route.params
  const computer = useComputer(at)
  const home = computer?.home
  const { news, items, over, older, known, senders } = useChat(computer, id)
  const listed = home?.sessions.find((session) => session.id === id)
  const session = news?.session ? { ...listed, ...news.session } : listed
  const bot = home?.bots.find((b) => b.home === id)
  const owner = home?.bots.find((b) => b.id === listed?.bot)
  const online = computer?.reach === 'online'
  const key = `${at}/${id}`
  const [text, setText] = useDraft(key)
  const [files, setFiles] = useState<Picked[]>([])
  const queue = news?.queue
  const [change, setChange] = useState<Change>()
  const left = useLeaving(at, id)
  const written = change ? change.text : text
  const write = change ? (words: string): void => setChange({ ...change, text: words }) : setText
  const quoting = useRef<(words: string) => void>(undefined)
  quoting.current = (words) => {
    const had = written.trimEnd()
    write(`${had}${had && '\n\n'}${words}\n\n`)
  }
  // The same each time, or all messages would be drawn anew with every letter that is typed.
  const quote = useCallback((words: string) => quoting.current?.(words), [])
  const source = useMemo(
    () => (computer ? { computer, session: id, known, senders, quote } : undefined),
    [computer, id, known, senders, quote]
  )
  const showPage = useCallback((page: PageLink) => computer && openPage(computer, id, page), [computer, id])
  const { steps } = useSettings()
  // The turn is over once its answer is there, and only then makes way for it.
  const writes = useWriting(id)
  const busy = writes || session?.state === 'working' || session?.state === 'asks'
  const shown = useMemo(() => turns(blocks(items?.items ?? []), busy, !steps), [items, busy, steps])
  // One line may fold all the steps that came. The list only asks again once it got longer.
  const before = useRef<{ start: number; blocks: number }>(undefined)
  const askOlder = useCallback((twice?: boolean) => {
    before.current = items && { start: items.start, blocks: shown.length }
    older(twice)
  }, [items, shown, older])
  useEffect(() => {
    const was = before.current
    if (was && items && items.start < was.start) {
      before.current = undefined
      if (shown.length <= was.blocks) {
        askOlder(true)
      }
    }
  }, [items, shown, askOlder])

  // What was looked at is new nowhere.
  const turn = session?.turn ?? 0
  const seen = listed?.seen ?? 0
  useEffect(() => {
    if (online && turn > seen && navigation.isFocused()) {
      computer?.ask('seen', { session: id, turn }).catch(() => {})
    }
  }, [computer, online, id, turn, seen, navigation])

  useEffect(() => {
    if (queue) {
      settle(at, id, queue)
    }
  }, [at, id, queue])

  // It is written again, before what was written since.
  const putBack = (words: string, picked: Picked[]): void => {
    setText([words, text === words ? '' : text].filter(Boolean).join('\n'))
    setFiles((since) => [...picked, ...since])
  }
  const refused = useRef(putBack)
  refused.current = putBack
  useEffect(
    () =>
      onRefused(at, id, (message, error) => {
        if (!message.marks) {
          refused.current(message.text, message.files)
        }
        toast(tr(`Not sent: ${said(error)}`, `没有发出去：${said(error)}`))
      }),
    [at, id]
  )

  const toEnd = useRef<() => void>(null)
  const send = (): void => {
    if (!computer) {
      return
    }
    if (!online) {
      return toast(tr('Not connected yet. What you wrote stays here.', '还没连上，写好的内容先留着。'))
    }
    void Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light)
    sendMessage(computer, id, text.trim(), files)
    toEnd.current?.()
    setText('')
    setFiles([])
  }

  // The computer holds the message as long as it is said to be changed.
  const changing = change?.id
  useEffect(() => {
    if (!computer || !changing) {
      return
    }
    const asked = { session: id, id: changing }
    const hold = setInterval(() => void computer.ask('queue.edit', asked).catch(() => {}), HOLD_EVERY)
    return () => {
      clearInterval(hold)
      // Also after it was saved, when there is nothing left to leave.
      computer.ask('queue.leave', asked).catch(() => {})
    }
  }, [computer, id, changing])

  const act = async (message: Queued, what: QueueAct): Promise<void> => {
    try {
      const told = await computer!.ask<{ text: string; files: { name: string; path: string }[] }>(
        `queue.${what}`,
        { session: id, id: message.id }
      )
      if (what === 'edit') {
        setChange({ id: message.id, text: told.text, files: told.files.map((file) => ({ ...file, uri: file.path })) })
      }
    } catch (error) {
      toast(said(error))
    }
  }

  const save = async (): Promise<void> => {
    if (!computer || !change) {
      return
    }
    try {
      const paths: { name: string; path: string }[] = []
      for (const file of change.files) {
        paths.push({ name: file.name, path: file.path ?? (await computer.put(id, file)) })
      }
      await computer.ask('queue.save', { session: id, id: change.id, text: change.text.trim(), files: paths })
      setChange(undefined)
    } catch (error) {
      if (queue && !queue.items.some((message) => message.id === change.id)) {
        // It went meanwhile, so what was changed is a message of its own.
        setChange(undefined)
        putBack(change.text, change.files)
      }
      toast(tr(`The change isn’t saved: ${said(error)}`, `修改没有保存：${said(error)}`))
    }
  }

  const attach = (pick: () => Promise<Picked[]>) => async (): Promise<void> => {
    closeSheet()
    try {
      const picked = await pick()
      const more = (had: Carried[]): Carried[] => [...had, ...picked].slice(0, 6)
      if (changing) {
        setChange((now) => now && { ...now, files: more(now.files) })
      } else {
        setFiles(more)
      }
    } catch (error) {
      toast(said(error))
    }
  }

  // A bot's own chat also leads to what its sessions and topics ask, as its row on the home page
  // speaks for them.
  const elsewhere =
    bot && home ? asksOf(home, bot).filter((ask) => 'topic' in ask || ask.session.id !== id) : []
  const title = bot?.name ?? (session ? titleOf(session) : '')
  const where = owner && !bot ? owner.name : computer ? nameOf(computer) : ''
  const state = !online
    ? computer?.reach === 'connecting' ? tr('Connecting…', '正在连接…') : tr('Offline', '离线')
    : session ? stateText(session.state) : ''
  const working = session?.state === 'working'
  const asked = online ? news?.prompt : undefined
  // The last one is still shown while its card folds away.
  const [prompt, setPrompt] = useState<Prompt>()
  if (asked && asked !== prompt) {
    setPrompt(asked)
  }
  // The question may not be drawn yet, so this only counts once it lasts.
  const unread = online && !!news && session?.state === 'asks' && !asked
  const [stuck, setStuck] = useState(false)
  useEffect(() => {
    const timer = setTimeout(() => setStuck(unread), unread ? 2500 : 0)
    return () => clearTimeout(timer)
  }, [unread])
  const queued = queue?.items ?? []
  const drawQueued = (message: Queued) => computer && (
    <QueuedMessage
      key={message.id}
      message={message}
      computer={computer}
      session={id}
      held={!!queue?.held}
      changing={message.id === changing}
      onAct={(what) => void act(message, what)}
    />
  )
  // One the computer has is shown as it has it, and it may have one the app was closed with.
  const mine = left.filter(
    (m) =>
      (news || m.state !== 'left') &&
      !queued.some((q) => q.id === m.id) &&
      !queue?.done.includes(m.id)
  )
  const pending = (
    <>
      {queued.filter((m) => m.state !== 'sent').map(drawQueued)}
      {mine.map((m) => (
        <LeavingMessage
          key={m.id}
          message={m}
          onAgain={() => (online ? sendAgain(computer, m.id) : toast(tr('Not connected yet.', '还没连上。')))}
          onRemove={() => forgetMessage(m.id)}
        />
      ))}
    </>
  )
  const waiting = queued.filter((m) => m.state === 'waiting').length
  const stop = (): void =>
    void computer?.ask('stop', { session: id, hold: true }).catch((e: unknown) => toast(said(e)))
  return (
    <Conversation
      bar={
        <Bar start={<Back />}>
          <Press
            style={s.title}
            onPress={() =>
              bot
                ? go('Bot', { computer: at, bot: bot.id })
                : computer && session && openSheet(titleOf(session), <About computer={computer} session={session} branch={news?.settings?.branch} />)
            }
            accessibilityLabel={bot ? tr(`${bot.name}: sessions, topics and settings`, `${bot.name} 的会话、话题和设置`) : title}
          >
            {bot && computer ? (
              <BotFace computer={computer} bot={bot} size={28} />
            ) : (
              session && <AgentIcon agent={session.agent} size={20} />
            )}
            <View style={s.names}>
              <Text style={s.name} numberOfLines={1}>{title}</Text>
              <Text style={s.where} numberOfLines={1}>
                {!!state && <Text style={working && online && { color: theme.statusGreen }}>{state} · </Text>}
                {where}
              </Text>
            </View>
            <Icon name={bot ? 'ChevronRight' : 'ChevronDown'} size={15} color={theme.textMuted} />
          </Press>
        </Bar>
      }
      pinned={elsewhere.map((ask) => {
        const to = 'topic' in ask ? ask.topic.id : ask.session.id
        return (
          <Appear key={to}>
            <Press
              style={s.pin}
              onPress={() =>
                'topic' in ask
                  ? go('Topic', { computer: at, topic: ask.topic.id })
                  : computer && openSession(computer, ask.session)
              }
            >
              <Icon name="CircleQuestionMark" size={20} color={theme.agentQuestion} />
              <View style={s.grow}>
                <Text style={s.pinTitle} numberOfLines={1}>
                  {'topic' in ask ? ask.topic.title : titleOf(ask.session)}
                </Text>
                <Text style={s.pinText} numberOfLines={1}>
                  {'topic' in ask ? tr('Something waits for your answer', '有问题等你回答') : askText(ask, ask.session.id)}
                </Text>
              </View>
              <Icon name="ChevronRight" size={16} color={theme.textMuted} />
            </Press>
          </Appear>
        )
      })}
      items={shown}
      keyOf={(block) => block.id}
      draw={(block) =>
        source ? (
          <PageContext value={showPage}>
            <BlockView block={block} source={source} />
          </PageContext>
        ) : (
          <View />
        )
      }
      onOlder={() => askOlder()}
      toEnd={toEnd}
      head={
        items && items.start > 0 && items.items.length >= MOST ? (
          <Text style={s.note}>{tr('See what came before on the computer', '更早的内容请在电脑上看')}</Text>
        ) : undefined
      }
      empty={
        over ? (
          <Text style={s.note}>{over}</Text>
        ) : !news ? (
          <Spinner size={24} />
        ) : queued.length + mine.length ? (
          <View style={s.whole}>
            {queued.filter((m) => m.state === 'sent').map(drawQueued)}
            {pending}
          </View>
        ) : (
          <Text style={s.note}>{working ? tr('It is starting…', '正在启动…') : tr('Say what to do.', '说说要做什么。')}</Text>
        )
      }
      tail={
        <>
          {queued.filter((m) => m.state === 'sent').map(drawQueued)}
          <Fold open={(working || writes) && !news?.prompt}>
            <Working />
          </Fold>
          {pending}
        </>
      }
    >
      <Fold open={!!asked}>
        {prompt && (
          <PromptCard
            key={prompt.key}
            prompt={prompt}
            answer={(answer) =>
              computer!.ask<{ taken: boolean }>('answer', { session: id, key: prompt.key, ...answer })
            }
          />
        )}
      </Fold>
      <Fold open={stuck}>
        <View style={s.stuck}>
          <Text style={s.stuckText}>
            {tr('It asks something that can’t be shown here. Answer it on the computer.', '它在问一件这里显示不了的事，请到电脑上回答。')}
          </Text>
          <Button
            label={tr('Stop it', '让它停下')}
            quiet
            onPress={stop}
          />
        </View>
      </Fold>
      {!online && (
        <Appear>
          <Text style={s.near}>
            {computer?.reach === 'over'
              ? tr('The pairing ended. Pair this computer again.', '配对已失效，请重新配对这台电脑。')
              : tr('Not connected. What you write stays here until you send it.', '没有连上。写好的内容会留着，连上后由你决定发不发。')}
          </Text>
        </Appear>
      )}
      <Fold open={online && !!queue?.held && waiting > 0}>
        <QueueBar
          warns
          text={tr(`Paused (${waiting})`, `已暂停 (${waiting})`)}
          action={tr('Continue all', '继续全部')}
          onPress={() => void computer?.ask('queue.resume', { session: id }).catch((e: unknown) => toast(said(e)))}
        />
      </Fold>
      <Fold open={!!change}>
        <QueueBar
          text={tr('Editing a queued message. Sending saves it to the queue.', '正在编辑排队的消息，点发送会保存到队列')}
          action={tr('Cancel', '取消编辑')}
          onPress={() => setChange(undefined)}
        />
      </Fold>
      <Composer
        text={written}
        onText={write}
        hint={tr('Message', '发送消息')}
        files={change ? change.files : files}
        onDropFile={(index) => {
          const rest = <T,>(had: T[]): T[] => had.filter((_, k) => k !== index)
          if (change) {
            setChange({ ...change, files: rest(change.files) })
          } else {
            setFiles(rest)
          }
        }}
        onAttach={() =>
          openSheet(
            tr('Add', '添加'),
            <Card lines>
              <Item icon="Image" title={tr('Photos and videos', '照片和视频')} onPress={() => void attach(pickPhotos)()} />
              <Item icon="Paperclip" title={tr('Files', '文件')} onPress={() => void attach(pickFiles)()} />
            </Card>
          )
        }
        onOptions={() =>
          computer &&
          openSheet(
            tr('Model and effort', '模型与强度'),
            <Options computer={computer} session={id} settings={news?.settings ?? null} />
          )
        }
        onSend={() => (change ? void save() : send())}
        onStop={working && online && !change ? stop : undefined}
      />
    </Conversation>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    whole: { alignSelf: 'stretch', flex: 1, justifyContent: 'flex-end' },
    title: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 8,
      maxWidth: 250,
      height: 44,
      paddingLeft: 8,
      paddingRight: 12,
      borderRadius: 22,
      backgroundColor: t.glassVeil,
      borderWidth: 1,
      borderColor: t.glassRim
    },
    names: { flexShrink: 1, minWidth: 0 },
    name: { fontSize: 15.5, lineHeight: 19, fontWeight: '600', color: t.textPrimary },
    where: { fontSize: 12, lineHeight: 15, color: t.textSecondary },
    pin: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 12,
      marginHorizontal: 16,
      marginVertical: 4,
      paddingHorizontal: 14,
      paddingVertical: 10,
      borderRadius: 16,
      backgroundColor: t.sheetGroup
    },
    pinTitle: { fontSize: 14, lineHeight: 19, fontWeight: '600', color: t.textPrimary },
    pinText: { marginTop: 1, fontSize: 14, lineHeight: 19, color: t.textSecondary },
    note: { fontSize: 14, lineHeight: 21, textAlign: 'center', color: t.textSecondary },
    near: { marginHorizontal: 22, marginBottom: 6, fontSize: 13, lineHeight: 19, color: t.textSecondary },
    stuck: {
      gap: 12,
      marginHorizontal: 16,
      marginBottom: 4,
      padding: 14,
      borderRadius: 24,
      borderWidth: 1,
      borderColor: t.answerCardBorder,
      backgroundColor: t.answerCardSurface
    },
    stuckText: { fontSize: 15, lineHeight: 21, color: t.textPrimary },
    head: { marginTop: 10, marginBottom: 8, marginHorizontal: 8, fontSize: 13, fontWeight: '500', color: t.textSecondary },
    loading: { alignItems: 'center', padding: 32 },
    model: { flexDirection: 'row', alignItems: 'center', gap: 10, minHeight: 50, paddingHorizontal: 16, paddingVertical: 7 },
    modelName: { fontSize: 15, lineHeight: 20, color: t.textPrimary },
    modelGroup: { fontSize: 12.5, lineHeight: 17, color: t.textMuted }
  })
