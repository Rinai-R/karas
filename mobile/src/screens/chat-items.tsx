import { memo, useEffect, useState } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import type { Computer } from '../desk/computer'
import { written, type Block } from '../desk/items'
import type { Item, Step, StepDetail, Subagent } from '../desk/types'
import { lasted, tr } from '../i18n'
import { useSettings } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { Press } from '../ui/basics'
import { Icon, type IconName } from '../ui/icon'
import { Code, Markdown } from '../ui/markdown'
import { Appear, Chevron, Fold, Spinner } from '../ui/motion'
import { said } from '../ui/sheet'

/** Where the steps of a conversation can be looked into. */
export type Source = { computer: Computer; session: string }

const ICONS: Record<Step['does'], IconName> = {
  read: 'FileSearch',
  edit: 'FilePen',
  run: 'Play',
  other: 'Wrench'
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
  const parts = [
    read && tr(`read ${read}`, `阅读 ${read} 次`),
    edit && tr(`edited ${edit}`, `编辑 ${edit} 处`),
    run && tr(`ran ${run} ${run > 1 ? 'commands' : 'command'}`, `运行 ${run} 条命令`),
    other && tr(`${other} other`, `其他 ${other} 步`)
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
      {!!detail.result?.trim() && !detail.diffs?.length && (
        <Code text={detail.result.trim().slice(0, 20_000)} most={280} />
      )}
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
        <Text style={[s.stepText, { color }]} numberOfLines={1}>
          {step ? `${doing(step)} ` : tr('Thought', '思考')}
          {!!step?.summary && <Text style={s.stepWhat}>{step.summary}</Text>}
        </Text>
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

function Steps({ source, items }: { source: Source; items: Item[] }) {
  const s = useStyles(make)
  const theme = useTheme()
  const { steps } = useSettings()
  const [turned, setTurned] = useState<boolean>()
  const open = turned ?? steps
  const last = items.at(-1)
  const running = last?.kind === 'step' && !last.done ? last : undefined
  if (items.length === 1) {
    return <StepRow source={source} item={items[0]!} />
  }
  const icon = items.find((item) => item.kind === 'step')
  return (
    <View>
      <Press style={s.step} onPress={() => setTurned(!open)} accessibilityState={{ expanded: open }}>
        {running ? (
          <Spinner size={15} />
        ) : (
          <Icon name={icon?.kind === 'step' ? ICONS[icon.does] : 'Sparkles'} size={15} color={theme.textSecondary} />
        )}
        <Text style={s.stepText} numberOfLines={1}>
          {running ? `${doing(running)} ${running.summary}` : summary(items)}
        </Text>
        <Chevron open={open} size={14} />
      </Press>
      <Fold open={open}>
        <View style={s.inside}>
          {items.map((item) => (
            <StepRow key={item.id} source={source} item={item} />
          ))}
        </View>
      </Fold>
    </View>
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

export function Bubble({ text: sent, images = 0, from, waiting }: {
  text: string
  images?: number
  from?: string
  waiting?: string
}) {
  const s = useStyles(make)
  const theme = useTheme()
  const { files, text } = written(sent)
  const long = text.length > 700 || text.split('\n').length > 14
  const [whole, setWhole] = useState(false)
  return (
    <View style={s.mine}>
      {!!from && <Text style={s.from}>{from}</Text>}
      <View style={[s.bubble, !!waiting && s.faint]}>
        {images > 0 && (
          <View style={s.images}>
            <Icon name="Image" size={15} color={theme.textSecondary} />
            <Text style={s.small}>{tr(`${images} attached`, `${images} 张图片`)}</Text>
          </View>
        )}
        {files.map((name, at) => (
          <View key={at} style={s.images}>
            <Icon name="Paperclip" size={15} color={theme.textSecondary} />
            <Text style={s.fileName} numberOfLines={1}>
              {name}
            </Text>
          </View>
        ))}
        {!!text && (
          <Text style={s.bubbleText} selectable numberOfLines={long && !whole ? 8 : undefined}>
            {text}
          </Text>
        )}
        {long && (
          <Press style={s.more} onPress={() => setWhole(!whole)}>
            <Text style={s.moreText}>{whole ? tr('Show less', '收起') : tr('Show all', '展开全部')}</Text>
          </Press>
        )}
      </View>
      {!!waiting && <Text style={s.from}>{waiting}</Text>}
    </View>
  )
}

export const BlockView = memo(function BlockView({ block, source }: { block: Block; source: Source }) {
  const s = useStyles(make)
  if (block.kind === 'steps') {
    return <Steps source={source} items={block.items} />
  }
  const { item } = block
  switch (item.kind) {
    case 'user':
      return <Bubble text={item.text} images={item.images} from={item.sender} />
    case 'assistant':
      return (
        <View style={s.answer}>
          <Markdown text={item.text} />
        </View>
      )
    case 'notice':
      return <Text style={s.notice}>{item.text}</Text>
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
})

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
    mine: { alignItems: 'flex-end', marginTop: 14, marginBottom: 12 },
    from: { marginBottom: 3, marginRight: 6, fontSize: 12, lineHeight: 16, color: t.textMuted },
    bubble: {
      maxWidth: '84%',
      paddingHorizontal: 14,
      paddingVertical: 10,
      borderRadius: 20,
      borderBottomRightRadius: 6,
      borderWidth: 1,
      borderColor: t.chatUserBorder,
      backgroundColor: t.chatUserSurface
    },
    faint: { opacity: 0.6 },
    bubbleText: { fontSize: 15.5 * t.text, lineHeight: 23 * t.text, color: t.textPrimary },
    fileName: { flexShrink: 1, fontSize: 14 * t.text, lineHeight: 20 * t.text, color: t.textSecondary },
    more: { paddingTop: 8 },
    moreText: { fontSize: 14 * t.text, lineHeight: 19 * t.text, color: t.actionText },
    images: { flexDirection: 'row', alignItems: 'center', gap: 6 },
    answer: { marginVertical: 5 },
    notice: { marginVertical: 8, fontSize: 13 * t.text, lineHeight: 19 * t.text, textAlign: 'center', color: t.textMuted },
    error: { marginVertical: 8, padding: 12, borderRadius: 12, backgroundColor: t.answerCardInset },
    errorText: { fontSize: 14 * t.text, lineHeight: 20 * t.text, color: t.statusRed },
    step: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 34 },
    stepText: { flex: 1, fontSize: 14 * t.text, lineHeight: 19 * t.text, color: t.textSecondary },
    stepWhat: { color: t.textMuted },
    small: { fontSize: 12.5, lineHeight: 17, color: t.textMuted, fontVariant: ['tabular-nums'] },
    agent: { flex: 1, fontSize: 14 * t.text, fontWeight: '500', color: t.textPrimary },
    inside: { marginLeft: 7, paddingLeft: 15, borderLeftWidth: 1, borderLeftColor: t.separator },
    loading: { padding: 12 },
    quiet: { paddingVertical: 8, fontSize: 13 * t.text, color: t.textMuted },
    thought: { paddingVertical: 6, fontSize: 14 * t.text, lineHeight: 21 * t.text, color: t.textSecondary },
    path: { marginTop: 4, fontSize: 12.5, color: t.textMuted }
  })
