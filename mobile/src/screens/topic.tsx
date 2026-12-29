import { useEffect, useState } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import type { Computer } from '../desk/computer'
import { useComputer } from '../desk/desks'
import type { Home, Member, Post, Topic, TopicNews } from '../desk/types'
import { agentName, tr } from '../i18n'
import { go, nav, type PageProps } from '../nav'
import { setDraft } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { AgentFace, BotFace } from '../ui/avatar'
import { Press } from '../ui/basics'
import { Composer, useDraft } from '../ui/composer'
import { Conversation } from '../ui/conversation'
import { Icon } from '../ui/icon'
import { Card, Item } from '../ui/list'
import { Markdown } from '../ui/markdown'
import { Appear, Spinner } from '../ui/motion'
import { Back, Bar } from '../ui/page'
import { closeSheet, openSheet, said, toast } from '../ui/sheet'
import { Bubble } from './chat-items'
import { confirm } from './sheets'

function Face({ computer, home, member, size }: { computer: Computer; home: Home; member?: Member; size: number }) {
  const bot = home.bots.find((b) => b.id === member?.bot)
  return bot ? (
    <BotFace computer={computer} bot={bot} size={size} />
  ) : (
    <AgentFace agent={member?.agent ?? ''} round={size} />
  )
}

function Members({ computer, home, topic }: { computer: Computer; home: Home; topic: Topic }) {
  return (
    <>
      <Card lines>
        {topic.members.map((member) => (
          <Item
            key={member.id}
            face={<Face computer={computer} home={home} member={member} size={32} />}
            title={member.name}
            detail={member.bot ? undefined : agentName(member.agent)}
            end={member.id === topic.lead ? tr('leads', '带队') : undefined}
            onPress={
              member.session
                ? () => {
                    closeSheet()
                    go('Chat', { computer: computer.id, session: member.session })
                  }
                : undefined
            }
          />
        ))}
      </Card>
      {!topic.archived && (
        <View style={{ marginTop: 14 }}>
          <Card>
            <Item
              icon="Trash2"
              title={tr('Archive topic', '归档话题')}
              danger
              chevron={false}
              onPress={() =>
                confirm(
                  tr('Archive this topic?', '归档这个话题？'),
                  tr('Its members stop, and nobody can post anymore. It can still be read.', '成员会停下，之后不能再发言，但还能查看。'),
                  tr('Archive', '归档'),
                  async () => {
                    await computer.ask('topic.archive', { topic: topic.id })
                    nav.goBack()
                  }
                )
              }
            />
          </Card>
        </View>
      )}
    </>
  )
}

/** The name that is being typed after an `@`, at the end of the text. */
const calling = (text: string): string | undefined => /(?:^|\s)@([^\s@]*)$/.exec(text)?.[1]

export function TopicPage({ route }: PageProps<'Topic'>) {
  const s = useStyles(make)
  const theme = useTheme()
  const { computer: at, topic: id } = route.params
  const computer = useComputer(at)
  const home = computer?.home
  const [news, setNews] = useState<TopicNews>()
  const [posts, setPosts] = useState<Post[]>([])
  const [over, setOver] = useState('')
  const [answering, setAnswering] = useState<number>()
  const [busy, setBusy] = useState(false)
  const [text, setText] = useDraft(`${at}/${id}`)
  const topic = news?.topic ?? home?.topics.find((t) => t.id === id)

  useEffect(() => {
    const following = computer?.follow<TopicNews>(
      'topic',
      () => ({ topic: id }),
      (next) => {
        setNews(next)
        setPosts((had) => {
          const from = next.posts[0]?.number ?? Infinity
          return [...had.filter((post) => post.number < from), ...next.posts]
        })
      },
      setOver
    )
    return () => following?.close()
  }, [computer, id])
  const latest = posts.at(-1)?.number ?? 0
  useEffect(() => {
    if (computer?.reach === 'online' && latest > (topic?.read ?? 0)) {
      computer.ask('topic.read', { topic: id, number: latest }).catch(() => {})
    }
  }, [computer, computer?.reach, id, latest, topic?.read])

  if (!computer || !home || !topic) {
    return (
      <Conversation bar={<Bar start={<Back />} />} items={[]} keyOf={String} draw={() => <View />} empty={<Spinner size={24} />}>
        {null}
      </Conversation>
    )
  }
  const open = posts.filter((post) => news?.open.includes(post.number))
  const question = open.find((post) => post.number === answering)
  const typed = calling(text)
  const called =
    typed === undefined
      ? []
      : topic.members.filter((m) => m.name.toLowerCase().startsWith(typed.toLowerCase()) && m.name !== typed)

  const send = async (): Promise<void> => {
    const words = text
    setBusy(true)
    setText('')
    try {
      await computer.ask('topic.post', { topic: id, text: words.trim(), settles: question?.number })
      setAnswering(undefined)
    } catch (error) {
      setText(words)
      setDraft(`${at}/${id}`, words)
      toast(tr(`Not sent: ${said(error)}`, `没有发出去：${said(error)}`))
    }
    setBusy(false)
  }
  const tag = (post: Post): string | undefined =>
    post.kind === 'question' ? tr('Question', '问题') : post.kind === 'decision' ? tr('Decision', '决定') : undefined

  return (
    <Conversation
      bar={
        <Bar start={<Back />}>
          <Press
            style={s.title}
            onPress={() => openSheet(topic.title, <Members computer={computer} home={home} topic={topic} />)}
          >
            <View style={s.names}>
              <Text style={s.name} numberOfLines={1}>{topic.title}</Text>
              <Text style={s.where} numberOfLines={1}>{topic.members.map((m) => m.name).join(tr(', ', '、'))}</Text>
            </View>
            <Icon name="ChevronDown" size={15} color={theme.textMuted} />
          </Press>
        </Bar>
      }
      pinned={
        open[0] &&
        !question && (
          <Appear>
            <Press style={s.pin} onPress={() => setAnswering(open[0]!.number)}>
              <Icon name="CircleQuestionMark" size={20} color={theme.agentQuestion} />
              <View style={s.grow}>
                <Text style={s.pinTitle}>{tr(`To decide · ${open.length}`, `待决定 · ${open.length}`)}</Text>
                <Text style={s.pinText} numberOfLines={1}>{`${open[0].name} · ${open[0].text}`}</Text>
              </View>
              <Text style={s.go}>{tr('Answer', '回答')}</Text>
            </Press>
          </Appear>
        )
      }
      items={posts}
      keyOf={(post) => String(post.number)}
      draw={(post) => {
        if (!post.from) {
          return <Bubble text={post.text} />
        }
        const label = tag(post)
        return (
          <View style={s.post}>
            <Face computer={computer} home={home} member={topic.members.find((m) => m.id === post.from)} size={30} />
            <View style={s.grow}>
              <View style={s.byline}>
                <Text style={s.by}>{post.name}</Text>
                {label && (
                  <View style={s.tag}>
                    <Text style={s.tagText}>{label}</Text>
                  </View>
                )}
              </View>
              <Markdown text={post.text} />
            </View>
          </View>
        )
      }}
      empty={over ? <Text style={s.note}>{over}</Text> : news ? <Text style={s.note}>{tr('No posts yet', '还没有人发言')}</Text> : <Spinner size={24} />}
    >
      {called.length > 0 && (
        <Appear style={s.called}>
          {called.map((member) => (
            <Press
              key={member.id}
              style={s.call}
              onPress={() => setText(text.replace(/@[^\s@]*$/, `@${member.name} `))}
            >
              <Face computer={computer} home={home} member={member} size={20} />
              <Text style={s.callName}>{member.name}</Text>
            </Press>
          ))}
        </Appear>
      )}
      {question && (
        <Press style={s.answering} onPress={() => setAnswering(undefined)}>
          <Text style={[s.pinText, s.grow]} numberOfLines={2}>
            {tr(`Answering ${question.name}: ${question.text}`, `正在回答 ${question.name}：${question.text}`)}
          </Text>
          <Icon name="X" size={16} color={theme.textMuted} />
        </Press>
      )}
      {topic.paused && !topic.archived && (
        <Text style={s.near}>
          {tr('Its members wait for you to say something before they go on.', '成员们互相叫得太多，已暂停，等你说句话再继续。')}
        </Text>
      )}
      {topic.archived ? (
        <Text style={s.near}>{tr('This topic is archived.', '这个话题已归档。')}</Text>
      ) : (
        <Composer
          text={text}
          onText={setText}
          hint={question ? tr('Write down the decision', '写下决定') : tr('@ calls a member', '@ 可以叫某个成员')}
          onSend={() => !busy && void send()}
        />
      )}
    </Conversation>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    title: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 8,
      maxWidth: 250,
      height: 44,
      paddingLeft: 16,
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
    pinText: { fontSize: 14, lineHeight: 19, color: t.textSecondary },
    go: { fontSize: 14, fontWeight: '600', color: t.actionText },
    post: { flexDirection: 'row', gap: 10, marginVertical: 9 },
    byline: { flexDirection: 'row', alignItems: 'center', gap: 6 },
    by: { fontSize: 13, lineHeight: 17, color: t.textMuted },
    tag: { paddingHorizontal: 7, paddingVertical: 1, borderRadius: 9, backgroundColor: t.agentQuestionTint },
    tagText: { fontSize: 12, lineHeight: 16, color: t.agentQuestionText },
    called: { flexDirection: 'row', flexWrap: 'wrap', gap: 6, marginHorizontal: 16, marginBottom: 4 },
    call: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 7,
      height: 36,
      paddingLeft: 8,
      paddingRight: 13,
      borderRadius: 18,
      backgroundColor: t.composerControl
    },
    callName: { fontSize: 14, color: t.textPrimary },
    answering: { flexDirection: 'row', alignItems: 'center', gap: 10, marginHorizontal: 22, paddingVertical: 6 },
    near: { marginHorizontal: 22, marginVertical: 8, fontSize: 13, lineHeight: 19, color: t.textSecondary },
    note: { fontSize: 14, color: t.textSecondary }
  })
