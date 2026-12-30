import { StackActions } from '@react-navigation/native'
import { StyleSheet, Text, View } from 'react-native'
import { useComputer } from '../desk/desks'
import { asksOf, homeOf, stateText, topicsOf, workersOf } from '../desk/look'
import { levelOf } from '../desk/notices'
import { canStay } from '../desk/stay'
import type { Bot } from '../desk/types'
import { tr } from '../i18n'
import { go, nav, type PageProps } from '../nav'
import { getSettings, setSettings, useSettings } from '../settings'
import { useStyles, type Theme } from '../theme'
import { BotFace } from '../ui/avatar'
import { GlassButton } from '../ui/basics'
import { Card, Heading, Item, Nothing } from '../ui/list'
import { Page } from '../ui/page'
import { SessionLine, TopicLine } from '../ui/rows'
import { openSheet } from '../ui/sheet'
import { levelText, NotifySheet } from './settings'
import { confirm, nameOf, openBegin, openTopicForm } from './sheets'

function useBot(id: string, botId: string) {
  const computer = useComputer(id)
  const home = computer?.home
  const bot = home?.bots.find((b) => b.id === botId)
  return computer && home && bot ? { computer, home, bot } : undefined
}

/** A bot: its sessions and topics. */
export function BotPage({ route }: PageProps<'Bot'>) {
  const s = useStyles(make)
  const { computer: at, bot: id } = route.params
  const found = useBot(at, id)
  if (!found) {
    return <Page>{null}</Page>
  }
  const { computer, home, bot } = found
  const sessions = workersOf(home, bot)
  const topics = topicsOf(home, bot)
  const main = homeOf(home, bot)
  const state = asksOf(home, bot).length
    ? 'asks'
    : [main, ...sessions].some((session) => session?.state === 'working')
      ? 'working'
      : (main?.state ?? 'done')
  return (
    <Page
      end={
        <GlassButton
          icon="Settings"
          label={tr(`${bot.name}'s settings`, `${bot.name} 的设置`)}
          onPress={() => go('BotSettings', { computer: at, bot: id })}
        />
      }
    >
      <View style={s.hero}>
        <BotFace computer={computer} bot={bot} size={76} />
        <Text style={s.name}>{bot.name}</Text>
        <Text style={s.where}>
          {computer.reach === 'online' ? stateText(state) : tr('Offline', '离线')} · {nameOf(computer)}
        </Text>
      </View>
      <Heading
        title={tr('Sessions', '会话')}
        count={sessions.length}
        action={tr('New', '新会话')}
        onAction={() => openBegin(at, id)}
      />
      <Card>
        {sessions.length ? (
          sessions.map((session) => <SessionLine key={session.id} computer={computer} session={session} />)
        ) : (
          <Nothing>{tr('It has no other sessions yet', '它还没有另开会话')}</Nothing>
        )}
      </Card>
      <Heading
        title={tr('Topics', '话题')}
        count={topics.length}
        action={tr('New', '新话题')}
        onAction={() => openTopicForm(at, id)}
      />
      <Card>
        {topics.length ? (
          topics.map((topic) => <TopicLine key={topic.id} computer={computer} home={home} topic={topic} />)
        ) : (
          <Nothing>
            {tr('It also starts one itself when several agents have to talk', '需要几个智能体一起商量时，它也会自己建')}
          </Nothing>
        )}
      </Card>
    </Page>
  )
}

function NotifyBot({ bot }: { bot: Bot }) {
  const { notify, notifyBots } = useSettings()
  return (
    <NotifySheet
      value={levelOf(bot, notify, notifyBots)}
      onPick={(next) => {
        const { [bot.id]: _, ...others } = getSettings().notifyBots
        // Like all others, it stays so when that is changed.
        setSettings({ notifyBots: next === notify ? others : { ...others, [bot.id]: next } })
      }}
    />
  )
}

export function BotSettingsPage({ route }: PageProps<'BotSettings'>) {
  const s = useStyles(make)
  const { notify, notifyBots } = useSettings()
  const { computer: at, bot: id } = route.params
  const found = useBot(at, id)
  if (!found) {
    return <Page>{null}</Page>
  }
  const { computer, bot } = found
  const level = levelOf(bot, notify, notifyBots)
  return (
    <Page title={tr(`${bot.name}'s settings`, `${bot.name} 的设置`)}>
      <View style={s.gap} />
      <Card lines>
        <Item
          icon="Smile"
          title={tr('Name and face', '名字和头像')}
          onPress={() => go('BotName', { computer: at, bot: id })}
        />
        <Item
          icon="FileText"
          title={tr('Instructions', '基础提示词')}
          detail={bot.prompt.trim().split('\n')[0] || tr('None', '未设置')}
          onPress={() => go('BotPrompt', { computer: at, bot: id })}
        />
        {canStay && (
          <Item
            icon="Bell"
            title={tr('Notifications', '通知')}
            end={levelText(level)}
            onPress={() => openSheet(tr('Notifications', '通知'), <NotifyBot bot={bot} />)}
          />
        )}
      </Card>
      <View style={s.gap} />
      <Card>
        <Item
          icon="Trash2"
          title={tr('Delete bot', '删除机器人')}
          danger
          onPress={() =>
            confirm(
              tr(`Delete ${bot.name}?`, `删除 ${bot.name}？`),
              tr('Its sessions stay, and belong to no bot then.', '它的会话会保留，之后不归任何机器人。'),
              tr('Delete', '删除'),
              async () => {
                await computer.ask('bot.delete', { id })
                nav.dispatch(StackActions.popToTop())
              }
            )
          }
        />
      </Card>
    </Page>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    hero: { alignItems: 'center', paddingBottom: 6 },
    name: { marginTop: 10, fontSize: 25, lineHeight: 31, fontWeight: '700', color: t.textPrimary },
    where: { marginTop: 4, fontSize: 14, lineHeight: 19, color: t.textSecondary },
    gap: { height: 20 }
  })
