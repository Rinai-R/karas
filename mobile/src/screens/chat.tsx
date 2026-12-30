import * as Haptics from 'expo-haptics'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import type { Computer, Following } from '../desk/computer'
import { useComputer } from '../desk/desks'
import { pickFiles, pickPhotos, type Picked } from '../desk/files'
import { blocks, merge, turns, type Items } from '../desk/items'
import { asksOf, askText, stateText, titleOf } from '../desk/look'
import type { ChatNews, Models, Prompt, Sender, Session } from '../desk/types'
import { tr } from '../i18n'
import { go, nav, type PageProps } from '../nav'
import { setDraft, useSettings } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { AgentIcon, BotFace } from '../ui/avatar'
import { Button, Pills, Press } from '../ui/basics'
import { Composer, useDraft } from '../ui/composer'
import { Conversation } from '../ui/conversation'
import { Icon } from '../ui/icon'
import { Card, Item } from '../ui/list'
import { Appear, Fold, Spinner } from '../ui/motion'
import { Back, Bar } from '../ui/page'
import { openSession } from '../ui/rows'
import { closeSheet, openSheet, said, toast } from '../ui/sheet'
import { useWriting } from '../ui/written'
import { BlockView, Bubble, Working } from './chat-items'
import { PromptCard } from './prompt-card'
import { confirm, nameOf, openName } from './sheets'

const STEP = 80

type Sending = { id: number; text: string; files: string[]; waiting: boolean }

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
  const older = useCallback(() => {
    // All there is was asked for already.
    if (items && items.start > 0 && items.items.length >= limit.current) {
      limit.current += STEP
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
  const [sending, setSending] = useState<Sending[]>([])
  const count = useRef(0)
  const source = useMemo(
    () => (computer ? { computer, session: id, known, senders } : undefined),
    [computer, id, known, senders]
  )
  const { steps } = useSettings()
  // The turn is over once its answer is there, and only then makes way for it.
  const writes = useWriting(id)
  const busy = writes || session?.state === 'working' || session?.state === 'asks'
  const shown = useMemo(() => turns(blocks(items?.items ?? []), busy, !steps), [items, busy, steps])

  // What was looked at is new nowhere.
  const turn = session?.turn ?? 0
  const seen = listed?.seen ?? 0
  useEffect(() => {
    if (online && turn > seen && navigation.isFocused()) {
      computer?.ask('seen', { session: id, turn }).catch(() => {})
    }
  }, [computer, online, id, turn, seen, navigation])

  const send = async (): Promise<void> => {
    if (!computer) {
      return
    }
    if (!online) {
      return toast(tr('Not connected yet. What you wrote stays here.', '还没连上，写好的内容先留着。'))
    }
    const message: Sending = { id: ++count.current, text: text.trim(), files: files.map((f) => f.name), waiting: false }
    const [words, picked] = [text, files]
    void Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light)
    setSending((all) => [...all, message])
    setText('')
    setFiles([])
    try {
      const paths: string[] = []
      for (const file of picked) {
        paths.push(await computer.put(id, file))
      }
      await computer.ask<{ waiting?: boolean }>('send', { session: id, text: message.text, files: paths }, (told) => {
        if (told.waiting) {
          setSending((all) => all.map((m) => (m.id === message.id ? { ...m, waiting: true } : m)))
        }
      })
    } catch (error) {
      // It is written again, before what was written since.
      setText([words, text === words ? '' : text].filter(Boolean).join('\n'))
      setDraft(key, words)
      setFiles((since) => [...picked, ...since])
      toast(tr(`Not sent: ${said(error)}`, `没有发出去：${said(error)}`))
    }
    setSending((all) => all.filter((m) => m.id !== message.id))
  }

  const attach = (pick: () => Promise<Picked[]>) => async (): Promise<void> => {
    closeSheet()
    try {
      const picked = await pick()
      setFiles((had) => [...had, ...picked].slice(0, 6))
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
      draw={(block) => (source ? <BlockView block={block} source={source} /> : <View />)}
      onOlder={older}
      empty={
        over ? (
          <Text style={s.note}>{over}</Text>
        ) : !news ? (
          <Spinner size={24} />
        ) : sending.length ? (
          <View style={s.whole}>
            {sending.map((m) => (
              <Bubble key={m.id} text={m.text || m.files.join('\n')} waiting={tr('Sending…', '正在发送…')} />
            ))}
          </View>
        ) : (
          <Text style={s.note}>{working ? tr('It is starting…', '正在启动…') : tr('Say what to do.', '说说要做什么。')}</Text>
        )
      }
      tail={
        <>
          <Fold open={(working || writes) && !news?.prompt}>
            <Working />
          </Fold>
          {sending.map((m) => (
            <Bubble
              key={m.id}
              text={m.text || m.files.join('\n')}
              waiting={m.waiting ? tr('Goes out when it is free', '等它空下来就发') : tr('Sending…', '正在发送…')}
            />
          ))}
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
            onPress={() => void computer?.ask('stop', { session: id }).catch((e: unknown) => toast(said(e)))}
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
      <Composer
        text={text}
        onText={setText}
        hint={tr('Message', '发送消息')}
        files={files}
        onDropFile={(index) => setFiles((had) => had.filter((_, k) => k !== index))}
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
        onSend={() => void send()}
        onStop={working && online ? () => void computer?.ask('stop', { session: id }).catch((e: unknown) => toast(said(e))) : undefined}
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
