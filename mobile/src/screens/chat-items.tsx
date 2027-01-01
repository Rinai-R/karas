import * as Clipboard from 'expo-clipboard'
import { memo, useEffect, useMemo, useState, type ReactNode } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import type { Computer } from '../desk/computer'
import { isSame, quotation, rows, voice, written, type Block, type Called } from '../desk/items'
import { withoutMarks } from '../desk/pictures'
import type { Item, Picture, Sender, Step, StepDetail, Subagent } from '../desk/types'
import { clock, lasted, tr } from '../i18n'
import { go } from '../nav'
import { useSettings } from '../settings'
import { faint, useStyles, useTheme, type Theme } from '../theme'
import { AgentIcon, BotFace } from '../ui/avatar'
import { Press } from '../ui/basics'
import { Icon, type IconName } from '../ui/icon'
import { AlbumContext, Code, LetterText } from '../ui/markdown'
import { firstLines, isPlain, letterStart, linesOf, picturesOf, readLetter } from '../ui/marks'
import { Appear, Chevron, Fold, Spinner } from '../ui/motion'
import { Thumbs, type Album } from '../ui/picture'
import { said, toast } from '../ui/sheet'
import { Written } from '../ui/written'
import { NotesCard } from './notes-card'

/** Where the steps of a conversation can be looked into. `known` are the items that were there when
 * it was opened, by their ids, and `senders` the others that wrote to it. */
export type Source = {
  computer: Computer
  session: string
  known: ReadonlySet<string>
  senders: Record<string, Sender>
  /** Puts a quotation into what is being written. */
  quote: (text: string) => void
}

const ICONS: Record<Step['does'], IconName> = {
  read: 'FileSearch',
  edit: 'FilePen',
  run: 'Play',
  other: 'Wrench'
}

/** What the computer tells in English, whatever it is set to. */
function noticeLabel(text: string): string {
  switch (text) {
    case "Memory couldn't be read, used what it was before":
      return tr(text, '这次没读到最新的记忆，沿用上次读到的')
    case "Memory couldn't be read, so it was left out":
      return tr(text, '没读到记忆，这次没有带上')
    default:
      return text
  }
}

function doing(step: Step): string {
  const names: Record<Step['does'], [string, string]> = {
    read: [tr('Read', '阅读'), tr('Reading', '正在阅读')],
    edit: [tr('Edited', '编辑'), tr('Editing', '正在编辑')],
    run: [tr('Ran', '运行'), tr('Running', '正在运行')],
    other: [step.name, step.name]
  }
  return names[step.does][step.done ? 0 : 1]
}

/** Several steps in a few words, such as “Read 3 files · ran 2 commands”. */
function summary(items: Item[]): string {
  const count = (does: Step['does']): number =>
    items.filter((item) => item.kind === 'step' && item.does === does).length
  const [read, edit, run, other] = [count('read'), count('edit'), count('run'), count('other')]
  const pictures = items.reduce((sum, item) => sum + (item.pictures?.length ?? 0), 0)
  const parts = [
    read && tr(`read ${read}`, `阅读 ${read} 次`),
    edit && tr(`edited ${edit}`, `编辑 ${edit} 处`),
    run && tr(`ran ${run} ${run > 1 ? 'commands' : 'command'}`, `运行 ${run} 条命令`),
    other && tr(`${other} other`, `其他 ${other} 步`),
    pictures && tr(`${pictures} ${pictures > 1 ? 'pictures' : 'picture'}`, `${pictures} 张图片`)
  ].filter(Boolean)
  const text = parts.join(' · ') || tr('thought', '思考过程')
  return text[0]!.toUpperCase() + text.slice(1)
}

function useNow(running: boolean): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!running) {
      return
    }
    const timer = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(timer)
  }, [running])
  return now
}

function took(started: number | null, ended: number | null, now: number): string {
  if (!started) {
    return ''
  }
  const ms = (ended ?? now) - started
  return ms < 1000 ? '' : lasted(ms)
}

function Detail({ source, item }: { source: Source; item: Item }) {
  const s = useStyles(make)
  const { computer, session } = source
  const [detail, setDetail] = useState<StepDetail>()
  const [trouble, setTrouble] = useState('')
  const done = item.kind !== 'step' || item.done
  useEffect(() => {
    let wanted = true
    computer.ask<StepDetail>('step', { session, id: item.id }).then(
      (found) => wanted && setDetail(found),
      (error: unknown) => wanted && setTrouble(said(error))
    )
    return () => {
      wanted = false
    }
  }, [computer, session, item.id, done])
  if (trouble) {
    return <Text style={s.quiet}>{trouble}</Text>
  }
  if (!detail) {
    return (
      <View style={s.loading}>
        <Spinner />
      </View>
    )
  }
  if (detail.text !== undefined) {
    return <Text style={s.thought}>{detail.text}</Text>
  }
  const command = detail.input?.command ?? detail.input?.cmd
  const input = typeof command === 'string' ? command : JSON.stringify(detail.input ?? {}, null, 2)
  const result = (item.pictures && detail.said !== undefined ? detail.said : detail.result)?.trim()
  return (
    <>
      {detail.diffs?.length ? (
        detail.diffs.map((diff) => (
          <View key={diff.path}>
            <Text style={s.path} numberOfLines={1} ellipsizeMode="head">
              {diff.path}
            </Text>
            <Code text={diff.text} language="diff" most={360} />
          </View>
        ))
      ) : (
        <Code text={input} most={200} />
      )}
      {!!result && !detail.diffs?.length && <Code text={result.slice(0, 20_000)} most={280} />}
    </>
  )
}

function StepRow({ source, item }: { source: Source; item: Item }) {
  const s = useStyles(make)
  const theme = useTheme()
  const [open, setOpen] = useState(false)
  const step = item.kind === 'step' ? item : undefined
  const running = !!step && !step.done
  const now = useNow(running)
  const color = step?.failed ? theme.statusRed : theme.textSecondary
  return (
    <View>
      <Press style={s.step} onPress={() => setOpen(!open)} accessibilityState={{ expanded: open }}>
        {running ? <Spinner size={15} /> : <Icon name={step ? ICONS[step.does] : 'Sparkles'} size={15} color={color} />}
        <Text style={[s.stepText, step?.path && s.stepDoes, { color }]} numberOfLines={1}>
          {step ? `${doing(step)} ` : tr('Thought', '思考')}
          {!!step?.summary && !step.path && <Text style={s.stepWhat}>{step.summary}</Text>}
        </Text>
        {!!step?.path && (
          // Its name is at the end, and has to be seen.
          <Text style={[s.stepText, s.stepWhat, s.stepPath]} numberOfLines={1} ellipsizeMode="head">
            {step.path}
          </Text>
        )}
        {!!step && step.added + step.removed > 0 && (
          <Text style={s.small}>
            <Text style={{ color: theme.chatDiffAdded }}>+{step.added}</Text>{' '}
            <Text style={{ color: theme.chatDiffRemoved }}>−{step.removed}</Text>
          </Text>
        )}
        {!!step && <Text style={s.small}>{took(step.started, step.ended, now)}</Text>}
      </Press>
      <Fold open={open}>
        <Detail source={source} item={item} />
      </Fold>
    </View>
  )
}

/** Steps below each other. The pictures of those that follow each other stand together, or five
 * that were looked at would fill the screen. */
function StepRows({ source, items }: { source: Source; items: Item[] }) {
  const s = useStyles(make)
  return items.map((item, at) => {
    const pictures: Picture[] = []
    if (item.pictures && !items[at + 1]?.pictures) {
      for (let from = at; items[from]?.pictures; from--) {
        pictures.unshift(...items[from]!.pictures!)
      }
    }
    return (
      <View key={item.id}>
        <StepRow source={source} item={item} />
        {pictures.length > 0 && <Thumbs album={{ ...source, pictures }} style={s.seen} />}
      </View>
    )
  })
}

/** One quiet line for several steps, which unfolds into them. */
function Folded({ items, start = false, children }: { items: Item[]; start?: boolean; children: ReactNode }) {
  const s = useStyles(make)
  const theme = useTheme()
  const [open, setOpen] = useState(start)
  const last = items.at(-1)
  const running = last?.kind === 'step' && !last.done ? last : undefined
  const icon = items.find((item) => item.kind === 'step')
  return (
    <View>
      <Press style={s.step} onPress={() => setOpen(!open)} accessibilityState={{ expanded: open }}>
        {running ? (
          <Spinner size={15} />
        ) : (
          <Icon name={icon?.kind === 'step' ? ICONS[icon.does] : 'Sparkles'} size={15} color={theme.textMuted} />
        )}
        <Text style={[s.stepText, running?.path && s.stepDoes]} numberOfLines={1}>
          {!running ? summary(items) : running.path ? doing(running) : `${doing(running)} ${running.summary}`}
        </Text>
        {!!running?.path && (
          <Text style={[s.stepText, s.stepPath]} numberOfLines={1} ellipsizeMode="head">
            {running.path}
          </Text>
        )}
        <Chevron open={open} size={14} />
      </Press>
      <Fold open={open}>
        <View style={s.inside}>{children}</View>
      </Fold>
    </View>
  )
}

function Steps({ source, items }: { source: Source; items: Item[] }) {
  const { steps } = useSettings()
  if (items.length === 1) {
    return <StepRows source={source} items={items} />
  }
  return (
    <Folded key={String(steps)} items={items} start={steps}>
      <StepRows source={source} items={items} />
    </Folded>
  )
}

const AGENT_ICONS: Record<Exclude<Subagent['state'], 'working'>, IconName> = {
  done: 'CircleCheck',
  failed: 'CircleX',
  stopped: 'CircleAlert'
}

function Agents({ agents }: { agents: Subagent[] }) {
  const s = useStyles(make)
  const theme = useTheme()
  const now = useNow(agents.some((agent) => agent.state === 'working'))
  return (
    <View>
      <View style={s.step}>
        <Icon name="Bot" size={15} color={theme.textSecondary} />
        <Text style={s.stepText}>
          {tr(`${agents.length} ${agents.length > 1 ? 'subagents' : 'subagent'}`, `已分给 ${agents.length} 个子智能体`)}
        </Text>
      </View>
      <View style={s.inside}>
        {agents.map((agent) => (
          <View key={agent.id} style={s.step}>
            {agent.state === 'working' ? (
              <Spinner size={15} />
            ) : (
              <Icon
                name={AGENT_ICONS[agent.state]}
                size={15}
                color={agent.state === 'failed' ? theme.statusRed : theme.textSecondary}
              />
            )}
            <Text style={s.agent} numberOfLines={1}>
              {agent.id}
            </Text>
            <Text style={s.small}>{took(agent.started, agent.ended, now)}</Text>
          </View>
        ))}
      </View>
    </View>
  )
}

/** The words of a message, of which only the first `few` lines show at first if it is `long`. */
function Words({ text, few, long }: { text: string; few: number; long: boolean }) {
  const s = useStyles(make)
  const [whole, setWhole] = useState(false)
  return (
    <>
      <Text style={s.words} selectable numberOfLines={long && !whole ? few : undefined}>
        {text}
      </Text>
      {long && (
        <Press style={s.more} onPress={() => setWhole(!whole)} accessibilityState={{ expanded: whole }}>
          <Text style={s.moreText}>{whole ? tr('Show less', '收起') : tr('Show all', '展开全部')}</Text>
        </Press>
      )}
    </>
  )
}

/** The pictures of a message, or how many there are if its computer doesn't give them. */
function Images({ count, album }: { count: number; album?: Album }) {
  const s = useStyles(make)
  const theme = useTheme()
  if (album?.pictures.length) {
    return <Thumbs album={album} style={s.sent} />
  }
  if (!count) {
    return null
  }
  return (
    <View style={s.images}>
      <Icon name="Image" size={15} color={theme.textSecondary} />
      <Text style={s.small}>{tr(`${count} attached`, `${count} 张图片`)}</Text>
    </View>
  )
}

export function Bubble({ text: sent, images = 0, album, waiting, answers }: {
  text: string
  images?: number
  album?: Album
  waiting?: string
  /** The question it settles. */
  answers?: string
}) {
  const s = useStyles(make)
  const theme = useTheme()
  const { files: all, text: words } = written(sent)
  const files = all.filter((name) => !album?.pictures.some((picture) => picture.src?.endsWith(`/${name}`)))
  const text = album?.pictures.length ? withoutMarks(words) : words
  return (
    <View style={s.mine}>
      <View style={[s.bubble, !!waiting && s.faint]}>
        {!!answers && (
          <Text style={s.answers} numberOfLines={2}>
            {answers}
          </Text>
        )}
        <Images count={images} album={album} />
        {files.map((name, at) => (
          <View key={at} style={s.images}>
            <Icon name="Paperclip" size={15} color={theme.textSecondary} />
            <Text style={s.fileName} numberOfLines={1}>
              {name}
            </Text>
          </View>
        ))}
        {!!text && <Words text={text} few={8} long={text.length > 700 || text.split('\n').length > 14} />}
      </View>
      {!!waiting && <Text style={s.waiting}>{waiting}</Text>}
    </View>
  )
}

/** What came from a topic. The user didn't write it, so it is no bubble. */
function Letter({ face, title, onOpen, children }: {
  face: ReactNode
  title: ReactNode
  /** Goes to where it came from. */
  onOpen?: () => void
  children: ReactNode
}) {
  const s = useStyles(make)
  const theme = useTheme()
  return (
    <View style={s.letter}>
      <Press style={s.letterHead} onPress={onOpen}>
        {face}
        <Text style={s.letterTitle} numberOfLines={1}>
          {title}
        </Text>
        {!!onOpen && <Icon name="ChevronRight" size={14} color={theme.textMuted} />}
      </Press>
      {children}
    </View>
  )
}

function copy(text: string): void {
  void Clipboard.setStringAsync(text)
  toast(tr('Copied', '已复制'))
}

/** How many lines show of a message from another session once it is unfolded, until all is asked
 * for. */
const FEW = 4

/** What a bot or another session told this one: a line among the steps, which unfolds below. A tap
 * on who it is from goes there. */
function SessionMessage({ sender, item, album, place, source }: {
  sender: Sender
  item: Extract<Item, { kind: 'user' }>
  album?: Album
  /** The same, also without pictures. */
  place: Album
  source: Source
}) {
  const s = useStyles(make)
  const theme = useTheme()
  const [open, setOpen] = useState(false)
  const [whole, setWhole] = useState(false)
  const { computer, quote } = source
  const { name, bot, agent, session } = sender

  const pictures = album?.pictures
  const { text, nodes, line, within, beside } = useMemo(() => {
    const isMarked = item.images > 0 && !!pictures?.length
    const text = isMarked ? withoutMarks(item.text) : item.text
    const nodes = readLetter(text)
    return { text, nodes, line: letterStart(nodes), ...picturesOf(nodes, pictures ?? []) }
  }, [item, pictures])
  const attached = pictures ? beside.length : item.images
  const count = attached + within

  const who = (
    <>
      <View style={s.face}>
        {bot ? (
          <BotFace computer={computer} bot={bot} size={17} />
        ) : agent ? (
          <AgentIcon agent={agent} size={15} />
        ) : (
          <Icon name="Terminal" size={15} color={theme.textMuted} />
        )}
      </View>
      {item.task && <Text style={s.task}>{tr('Task', '任务')}</Text>}
      <Text style={s.sender} numberOfLines={1}>
        {name}
      </Text>
    </>
  )
  const from = [s.from, !open && s.fromShort]
  const toggle = (): void => {
    if (!open) {
      // It starts out short again.
      setWhole(false)
    }
    setOpen(!open)
  }

  const plain = isPlain(nodes)
  // One line more than it would show isn't worth folding.
  const long = (plain ? rows(text, theme.text) : linesOf(nodes, theme.text)) > FEW + 1
  const cut = long && !whole
  return (
    <View>
      <View style={s.told}>
        {!!session && (
          <Press
            style={from}
            onPress={() => go('Chat', { computer: computer.id, session })}
            accessibilityRole="link"
            accessibilityLabel={tr(`Open the session of ${name}`, `打开 ${name} 的会话`)}
          >
            {who}
          </Press>
        )}
        <Press
          style={s.begin}
          onPress={toggle}
          accessibilityLabel={[item.task && tr('Task', '任务'), name, line].filter(Boolean).join(' · ')}
          accessibilityState={{ expanded: open }}
        >
          {!session && <View style={from}>{who}</View>}
          {count > 0 && (
            <View style={s.count}>
              <Icon name="Image" size={13} color={theme.textMuted} />
              {count > 1 && <Text style={s.small}>{count}</Text>}
            </View>
          )}
          <Text style={s.start} numberOfLines={1}>
            {/* Unfolded, it would only be there twice. */}
            {open ? '' : line}
          </Text>
          <Chevron open={open} size={14} />
        </Press>
      </View>
      <Fold open={open}>
        <View style={s.letterBody}>
          <Images count={attached} album={album && { ...album, pictures: beside }} />
          {plain && !!text && (
            <Text style={s.words} selectable numberOfLines={cut ? FEW : undefined}>
              {text}
            </Text>
          )}
          {!plain && (
            <AlbumContext value={place}>
              <LetterText nodes={cut ? firstLines(nodes, FEW, theme.text) : nodes} />
            </AlbumContext>
          )}
          <View style={s.tools}>
            {long && (
              <Press style={s.all} onPress={() => setWhole(!whole)} accessibilityState={{ expanded: whole }}>
                <Text style={s.moreText}>{whole ? tr('Show less', '收起') : tr('Show all', '展开全部')}</Text>
              </Press>
            )}
            <Text style={[s.small, s.when]}>{clock(item.time)}</Text>
            {!!text && (
              <>
                <Press style={s.tool} accessibilityLabel={tr('Copy', '复制')} onPress={() => copy(item.text)}>
                  <Icon name="Copy" size={16} color={theme.textMuted} />
                </Press>
                <Press style={s.tool} accessibilityLabel={tr('Quote', '引用')} onPress={() => quote(quotation(text))}>
                  <Icon name="Quote" size={16} color={theme.textMuted} />
                </Press>
              </>
            )}
          </View>
        </View>
      </Fold>
    </View>
  )
}

function TopicCall({ call, computer }: { call: Called; computer: Computer }) {
  const s = useStyles(make)
  const theme = useTheme()
  const [whole, setWhole] = useState(false)
  const { topic } = call
  const there = !!topic && !!computer.home?.topics.some((t) => t.id === topic)
  return (
    <Letter
      face={<Icon name="MessageSquare" size={15} color={theme.textMuted} />}
      title={tr(`Topic: ${call.title}`, `话题「${call.title}」`)}
      onOpen={there ? () => go('Topic', { computer: computer.id, topic }) : undefined}
    >
      {call.posts.length > 0 && (
        <Press style={s.callPosts} onPress={() => setWhole(!whole)} accessibilityState={{ expanded: whole }}>
          {call.posts.map((post) => (
            <Text key={post.number} style={s.callText} numberOfLines={whole ? undefined : 3}>
              <Text style={s.callName}>
                {post.name === 'the user' ? tr('You', '你') : post.name}
                {post.kind === 'question' ? tr(' asks', ' 提问') : ''}
              </Text>
              {tr(': ', '：')}
              {post.text}
            </Text>
          ))}
        </Press>
      )}
    </Letter>
  )
}

/** Ends an answer: copies it, and tells when it came. */
function Foot({ text, time }: { text: string; time: string }) {
  const s = useStyles(make)
  const theme = useTheme()
  return (
    <View style={s.foot}>
      <Press
        style={s.copy}
        hitSlop={6}
        accessibilityLabel={tr('Copy', '复制')}
        onPress={() => copy(text)}
      >
        <Icon name="Copy" size={15} color={theme.textMuted} />
      </Press>
      <Text style={s.small}>{clock(time)}</Text>
    </View>
  )
}

const stepsOf = (blocks: Block[]): Item[] =>
  blocks.flatMap((block) =>
    block.kind === 'steps' ? block.items : block.kind === 'item' && block.item.kind === 'step' ? [block.item] : []
  )

export const BlockView = memo(function BlockView({ block, source }: { block: Block; source: Source }) {
  const s = useStyles(make)
  const pictures = block.kind === 'item' ? block.item.pictures : undefined
  const { computer, session } = source
  const album = useMemo(() => pictures && { computer, session, pictures }, [computer, session, pictures])
  const place = useMemo(() => ({ computer, session, pictures: pictures ?? [] }), [computer, session, pictures])
  if (block.kind === 'steps') {
    return <Steps source={source} items={block.items} />
  }
  if (block.kind === 'turn') {
    return (
      <Folded items={stepsOf(block.blocks)}>
        {block.blocks.map((inner) =>
          inner.kind === 'steps' ? (
            <StepRows key={inner.id} source={source} items={inner.items} />
          ) : (
            <BlockView key={inner.id} block={inner} source={source} />
          )
        )}
      </Folded>
    )
  }
  const { item } = block
  switch (item.kind) {
    case 'user': {
      const by = voice(item, source.senders)
      const { text, images } = item
      switch (by.from) {
        case 'topic':
          return <TopicCall call={by.call} computer={source.computer} />
        case 'session':
          return <SessionMessage sender={by.sender} item={item} album={album} place={place} source={source} />
        case 'user':
          return item.notes ? (
            <NotesCard notes={item.notes} album={album} />
          ) : (
            <Bubble text={text} images={images} album={album} />
          )
      }
    }
    case 'assistant':
      return (
        <View style={s.answer}>
          <AlbumContext value={place}>
            <Written
              id={`${source.session}/${item.id}`}
              text={item.text}
              fresh={!source.known.has(item.id)}
              foot={block.last && <Foot text={item.text} time={item.time} />}
            />
          </AlbumContext>
        </View>
      )
    case 'notice':
      return <Text style={s.notice}>{noticeLabel(item.text)}</Text>
    case 'error':
      return (
        <View style={s.error}>
          <Text style={s.errorText} selectable>
            {item.text}
          </Text>
        </View>
      )
    case 'step':
      return <Agents agents={item.agents} />
    case 'thinking':
      return null
  }
}, (before, now) => before.source === now.source && isSame(before.block, now.block))

export function Working() {
  const s = useStyles(make)
  return (
    <Appear style={s.step}>
      <Spinner size={15} />
      <Text style={s.stepText}>{tr('Working', '正在工作')}</Text>
    </Appear>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    mine: { alignItems: 'flex-end', marginTop: 18, marginBottom: 14 },
    waiting: { marginVertical: 4, marginRight: 6, fontSize: 12, lineHeight: 16, color: t.textMuted },
    bubble: {
      maxWidth: '84%',
      paddingHorizontal: 16,
      paddingVertical: 10,
      borderRadius: 22,
      backgroundColor: t.chatUserSurface
    },
    faint: { opacity: 0.6 },
    words: { fontSize: 16 * t.text, lineHeight: 24 * t.text, color: t.textPrimary },
    answers: {
      marginBottom: 6,
      paddingLeft: 9,
      borderLeftWidth: 2,
      borderLeftColor: faint(t.actionText, 0.45),
      fontSize: 13 * t.text,
      lineHeight: 18 * t.text,
      color: t.textSecondary
    },
    fileName: { flexShrink: 1, fontSize: 14 * t.text, lineHeight: 20 * t.text, color: t.textSecondary },
    more: { paddingTop: 8 },
    moreText: { fontSize: 14 * t.text, lineHeight: 19 * t.text, color: t.actionText },
    images: { flexDirection: 'row', alignItems: 'center', gap: 6 },
    answer: { marginVertical: 4 },
    foot: { flexDirection: 'row', alignItems: 'center', gap: 8, marginTop: 4, marginBottom: 6 },
    copy: { width: 30, height: 30, marginLeft: -7, alignItems: 'center', justifyContent: 'center' },
    letter: {
      marginTop: 18,
      marginBottom: 12,
      borderRadius: 16,
      borderWidth: 1,
      borderColor: t.borderSubtle
    },
    letterHead: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 42, paddingHorizontal: 14 },
    letterTitle: { flex: 1, fontSize: 13.5 * t.text, lineHeight: 19 * t.text, color: t.textSecondary },
    // Its two parts are as high as a finger needs, and so are the buttons below it.
    told: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 44 },
    from: { flexShrink: 1, flexDirection: 'row', alignItems: 'center', gap: 8, minWidth: 44, minHeight: 44 },
    fromShort: { maxWidth: '46%' },
    // As wide as the icon of a step, so that the words of both begin at one line.
    face: { width: 15, alignItems: 'center' },
    task: { fontSize: 14 * t.text, lineHeight: 19 * t.text, color: t.textMuted },
    sender: { flexShrink: 1, fontSize: 14 * t.text, lineHeight: 19 * t.text, fontWeight: '500', color: t.textPrimary },
    begin: { flex: 1, flexDirection: 'row', alignItems: 'center', gap: 8, minWidth: 44, minHeight: 44 },
    count: { flexDirection: 'row', alignItems: 'center', gap: 3 },
    start: { flex: 1, fontSize: 14 * t.text, lineHeight: 19 * t.text, color: t.textMuted },
    letterBody: {
      gap: 6,
      marginBottom: 8,
      paddingHorizontal: 14,
      paddingTop: 11,
      borderRadius: 14,
      backgroundColor: faint(t.textPrimary, t.isDark ? 0.045 : 0.035)
    },
    tools: { flexDirection: 'row', alignItems: 'center', minHeight: 44, marginRight: -12 },
    all: { justifyContent: 'center', minHeight: 44, paddingRight: 14 },
    when: { flex: 1, textAlign: 'right', marginRight: 6 },
    tool: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
    callPosts: { gap: 6, paddingHorizontal: 14, paddingBottom: 12 },
    callText: { fontSize: 14.5 * t.text, lineHeight: 21 * t.text, color: t.textPrimary },
    callName: { fontWeight: '600' },
    notice: { marginVertical: 8, fontSize: 13 * t.text, lineHeight: 19 * t.text, textAlign: 'center', color: t.textMuted },
    error: { marginVertical: 8, padding: 12, borderRadius: 12, backgroundColor: t.answerCardInset },
    errorText: { fontSize: 14 * t.text, lineHeight: 20 * t.text, color: t.statusRed },
    step: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 36 },
    // Only as wide as it is, so that what follows stands right behind it.
    stepText: { flexShrink: 1, fontSize: 14 * t.text, lineHeight: 19 * t.text, color: t.textSecondary },
    stepWhat: { color: t.textMuted },
    stepDoes: { flexShrink: 0 },
    stepPath: { marginLeft: -4 },
    small: { fontSize: 12.5, lineHeight: 17, color: t.textMuted, fontVariant: ['tabular-nums'] },
    agent: { flex: 1, fontSize: 14 * t.text, fontWeight: '500', color: t.textPrimary },
    seen: { marginLeft: 23, marginBottom: 8 },
    sent: { marginVertical: 4 },
    inside: { marginLeft: 7, paddingLeft: 14, borderLeftWidth: 1, borderLeftColor: t.separator },
    loading: { padding: 12 },
    quiet: { paddingVertical: 8, fontSize: 13 * t.text, color: t.textMuted },
    thought: { paddingVertical: 6, fontSize: 14 * t.text, lineHeight: 21 * t.text, color: t.textSecondary },
    path: { marginTop: 4, fontSize: 12.5, color: t.textMuted }
  })
