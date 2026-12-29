import { StyleSheet, Text, View } from 'react-native'
import type { Computer } from '../desk/computer'
import { asksOf, askText, homeOf, markOf, sayOf, titleOf, workersOf } from '../desk/look'
import type { Bot, Home, Session, Topic } from '../desk/types'
import { ago, tr } from '../i18n'
import { go } from '../nav'
import { setSettings, toggled, useSettings } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { AgentFace, AgentIcon, BotFace, Waits, type Mark } from './avatar'
import { Press } from './basics'
import { Line } from './list'
import { Chevron, Fold, Spinner } from './motion'
import { toast, said } from './sheet'

export const openSession = (computer: Computer, session: Session): void =>
  go('Chat', { computer: computer.id, session: session.id })

/** Opens a bot's main conversation, and starts it if there is none. */
export async function openBot(computer: Computer, home: Home, bot: Bot): Promise<void> {
  const main = homeOf(home, bot)
  if (main) {
    return openSession(computer, main)
  }
  toast(tr(`Starting ${bot.name}…`, `正在启动 ${bot.name}…`))
  try {
    const { session } = await computer.ask<{ session: string }>('start', { bot: bot.id, home: true })
    go('Chat', { computer: computer.id, session })
  } catch (error) {
    toast(said(error))
  }
}

export function SessionLine({
  computer,
  session,
  where
}: {
  computer: Computer
  session: Session
  /** Tells the computer, where sessions of several are listed. */
  where?: boolean
}) {
  const offline = computer.reach !== 'online'
  const place = where ? `${computer.home?.computer ?? ''}${offline ? tr(' offline', ' 离线') : ''}` : ''
  const say = sayOf(session)
  return (
    <Line
      face={<AgentFace agent={session.agent} mark={markOf(session)} />}
      title={titleOf(session)}
      preview={session.state === 'asks' || !place ? say : `${place} · ${say}`}
      time={ago(session.at)}
      dim={offline}
      onPress={() => openSession(computer, session)}
    />
  )
}

export function TopicLine({ computer, home, topic }: { computer: Computer; home: Home; topic: Topic }) {
  const s = useStyles(make)
  const faces = topic.members.slice(0, 2)
  const mark: Mark = topic.open && !topic.archived ? 'asks' : undefined
  return (
    <Line
      face={
        <View style={s.stack}>
          {faces.map((member, at) => {
            const bot = home.bots.find((b) => b.id === member.bot)
            const last = at === faces.length - 1 ? mark : undefined
            return (
              <View key={member.id} style={at > 0 && s.stacked}>
                {bot ? (
                  <BotFace computer={computer} bot={bot} size={28} mark={last} />
                ) : (
                  <AgentFace agent={member.agent} round={28} mark={last} />
                )}
              </View>
            )
          })}
        </View>
      }
      title={topic.title}
      preview={topic.archived ? tr('Archived', '已归档') : topic.say || tr('No posts yet', '还没有人发言')}
      time={ago(topic.at)}
      dim={computer.reach !== 'online' || topic.archived}
      onPress={() => go('Topic', { computer: computer.id, topic: topic.id })}
    />
  )
}

function WorkerLine({ computer, session }: { computer: Computer; session: Session }) {
  const s = useStyles(make)
  const theme = useTheme()
  const mark = markOf(session)
  return (
    <Press style={[s.worker, computer.reach !== 'online' && s.dim]} lights onPress={() => openSession(computer, session)}>
      <View>
        <AgentIcon agent={session.agent} />
        {mark === 'asks' && (
          <View style={s.workerMark}>
            <Waits />
          </View>
        )}
      </View>
      <Text style={s.workerName} numberOfLines={1}>
        {titleOf(session)}
      </Text>
      {mark === 'working' ? (
        <Spinner />
      ) : (
        <Text style={[s.time, mark === 'failed' && { color: theme.statusRed }]}>
          {mark === 'failed' ? tr('Failed', '出错') : ago(session.at)}
        </Text>
      )}
    </Press>
  )
}

/** A bot, and under it the sessions it has. Closed, it stands for them too; opened, each of them
 * says its own. */
export function BotLine({
  computer,
  home,
  bot,
  plain
}: {
  computer: Computer
  home: Home
  bot: Bot
  /** Without its sessions, as in a search. */
  plain?: boolean
}) {
  const s = useStyles(make)
  const { opened } = useSettings()
  const main = homeOf(home, bot)
  const workers = plain ? [] : workersOf(home, bot)
  const open = workers.length > 0 && opened.includes(bot.id)
  const asks = asksOf(home, bot).filter(
    (ask) => !open || 'topic' in ask || ask.session.id === main?.id
  )
  const busy = main?.state === 'working' || (!open && workers.some((w) => w.state === 'working'))
  const mark: Mark = asks.length
    ? 'asks'
    : main?.state === 'failed'
      ? 'failed'
      : busy
        ? 'working'
        : undefined
  const latest = Math.max(main?.at ?? 0, ...(open ? [] : workers.map((w) => w.at)))
  const preview = asks[0]
    ? askText(asks[0], main?.id)
    : main
      ? sayOf(main)
      : tr('Tap to start talking', '点一下开始对话')
  return (
    <View>
      <Line
        face={<BotFace computer={computer} bot={bot} mark={mark} />}
        title={bot.name}
        preview={preview}
        time={ago(latest)}
        dim={computer.reach !== 'online'}
        onPress={() => void openBot(computer, home, bot)}
        end={
          workers.length > 0 && (
            <Press
              style={s.unfold}
              onPress={() => setSettings({ opened: toggled(opened, bot.id) })}
              accessibilityLabel={
                open
                  ? tr(`Hide ${bot.name}'s sessions`, `收起 ${bot.name} 的会话`)
                  : tr(`Show ${bot.name}'s ${workers.length} sessions`, `展开 ${bot.name} 的 ${workers.length} 个会话`)
              }
              accessibilityState={{ expanded: open }}
            >
              <Text style={s.number}>{workers.length}</Text>
              <Chevron open={open} />
            </Press>
          )
        }
      />
      <Fold open={open}>
        <View style={s.workers}>
          <View style={s.thread} />
          {workers.map((session) => (
            <WorkerLine key={session.id} computer={computer} session={session} />
          ))}
        </View>
      </Fold>
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    stack: { flexDirection: 'row', minWidth: 44 },
    stacked: { marginLeft: -12 },
    unfold: {
      position: 'absolute',
      right: 0,
      top: 0,
      height: 64,
      width: 68,
      flexDirection: 'row',
      alignItems: 'flex-end',
      justifyContent: 'flex-end',
      gap: 2,
      paddingRight: 13,
      paddingBottom: 11
    },
    number: { fontSize: 14, lineHeight: 17, color: t.textMuted, fontVariant: ['tabular-nums'] },
    workers: { paddingBottom: 6 },
    thread: {
      position: 'absolute',
      left: 31,
      top: 0,
      bottom: 28,
      width: 1,
      backgroundColor: t.separator
    },
    worker: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      minHeight: 46,
      paddingLeft: 48,
      paddingRight: 16
    },
    dim: { opacity: 0.55 },
    workerMark: { position: 'absolute', right: -4, bottom: -3 },
    workerName: { flex: 1, fontSize: 15, lineHeight: 20, color: t.textPrimary },
    time: { fontSize: 13, lineHeight: 17, color: t.textMuted }
  })
