import { StackActions } from '@react-navigation/native'
import { StyleSheet, Text, View } from 'react-native'
import { useComputer } from '../desk/desks'
import { asksOf, homeOf, stateText, topicsOf, workersOf } from '../desk/look'
import { tr } from '../i18n'
import { go, nav, type PageProps } from '../nav'
import { useStyles, type Theme } from '../theme'
import { BotFace } from '../ui/avatar'
import { GlassButton } from '../ui/basics'
import { Card, Heading, Item, Nothing } from '../ui/list'
import { Page } from '../ui/page'
import { SessionLine, TopicLine } from '../ui/rows'
import { confirm, nameOf, openBegin } from './sheets'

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
      <Heading title={tr('Topics', '话题')} count={topics.length} />
      <Card>
        {topics.length ? (
          topics.map((topic) => <TopicLine key={topic.id} computer={computer} home={home} topic={topic} />)
        ) : (
          <Nothing>
            {tr('It starts one when several agents have to talk', '需要几个智能体一起商量时，它会自己建')}
          </Nothing>
        )}
      </Card>
    </Page>
  )
}

export function BotSettingsPage({ route }: PageProps<'BotSettings'>) {
  const s = useStyles(make)
  const { computer: at, bot: id } = route.params
  const found = useBot(at, id)
  if (!found) {
    return <Page>{null}</Page>
  }
  const { computer, bot } = found
  const edit = (): void => go('BotForm', { computer: at, bot: id })
  return (
    <Page title={tr(`${bot.name}'s settings`, `${bot.name} 的设置`)}>
      <View style={s.gap} />
      <Card lines>
        <Item icon="Smile" title={tr('Name and face', '名字和头像')} onPress={edit} />
        <Item
          icon="FileText"
          title={tr('Instructions', '基础提示词')}
          detail={bot.prompt.trim().split('\n')[0] || tr('None', '未设置')}
          onPress={edit}
        />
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
