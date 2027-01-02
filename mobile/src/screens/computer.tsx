import { ScrollView, StyleSheet, Text, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import type { Computer } from '../desk/computer'
import { removeComputer, useComputer, useComputers } from '../desk/desks'
import { loose, waits } from '../desk/look'
import { tr } from '../i18n'
import { go, nav, type PageProps } from '../nav'
import { useStyles, useTheme, type Theme } from '../theme'
import { Waits } from '../ui/avatar'
import { GlassButton } from '../ui/basics'
import { Icon } from '../ui/icon'
import { Card, Heading, Item } from '../ui/list'
import { Page } from '../ui/page'
import { BotLine, SessionLine } from '../ui/rows'
import { closeSheet, openSheet } from '../ui/sheet'
import { confirm, nameOf, reachText } from './sheets'

const wayText = (way: Computer['way']): string =>
  way === 'direct' ? tr('Same network', '局域网直连') : tr('Relay', '中继')

export function Computers() {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  const computers = useComputers()
  const on = computers.filter((computer) => computer.reach === 'online')
  const off = computers.filter((computer) => computer.reach !== 'online')
  const row = (computer: Computer) => {
    const count = computer.home?.sessions.length ?? 0
    return (
      <Item
        key={computer.id}
        icon="Laptop"
        title={nameOf(computer)}
        detail={
          computer.reach === 'online'
            ? `${wayText(computer.way)} · ${tr(`${count} sessions`, `${count} 个会话`)}`
            : `${reachText(computer)} · ${tr(`${count} sessions`, `${count} 个会话`)}`
        }
        end={waits(computer) && <Waits />}
        onPress={() => go('Computer', { computer: computer.id })}
      />
    )
  }
  return (
    <ScrollView
      contentContainerStyle={[s.list, { paddingBottom: insets.bottom + 112 }]}
      showsVerticalScrollIndicator={false}
    >
      {on.length > 0 && (
        <>
          <Heading title={tr('Connected', '已连接')} count={on.length} />
          <Card lines>{on.map(row)}</Card>
        </>
      )}
      {off.length > 0 && (
        <>
          <Heading title={tr('Not connected', '未连接')} count={off.length} />
          <Card lines>{off.map(row)}</Card>
        </>
      )}
      <View style={s.gap} />
      <Card>
        <Item icon="Plus" title={tr('Add a computer', '添加电脑')} onPress={() => go('Pair', undefined)} />
      </Card>
    </ScrollView>
  )
}

export function ComputerPage({ route }: PageProps<'Computer'>) {
  const s = useStyles(make)
  const theme = useTheme()
  const computer = useComputer(route.params.computer)
  if (!computer) {
    return <Page>{null}</Page>
  }
  const { home } = computer
  const name = nameOf(computer)
  const online = computer.reach === 'online'
  const more = (): void =>
    openSheet(
      name,
      <Card lines>
        <Item
          icon="RefreshCw"
          title={tr('Connect again', '重新连接')}
          chevron={false}
          onPress={() => {
            computer.reconnect()
            closeSheet()
          }}
        />
        <Item
          icon="Trash2"
          title={tr('Unpair', '取消配对')}
          danger
          chevron={false}
          onPress={() =>
            confirm(
              tr(`Unpair ${name}?`, `取消和 ${name} 的配对？`),
              tr(
                'This phone forgets it. Also remove the phone on the computer, in Settings > Remote control.',
                '手机上不再能看到它。电脑那边也请在「设置 > 远程控制」里移除这台手机。'
              ),
              tr('Unpair', '取消配对'),
              async () => {
                nav.goBack()
                await removeComputer(computer.id)
              }
            )
          }
        />
      </Card>
    )
  const sessions = home ? loose(home) : []
  const used = <Icon name="Check" size={16} color={theme.statusGreen} />
  return (
    <Page title={name} end={<GlassButton icon="Ellipsis" label={tr('More', '更多')} onPress={more} />}>
      <View style={s.id}>
        <Icon name="Laptop" size={42} />
        <View style={s.grow}>
          <Text style={s.name}>{name}</Text>
          <View style={s.reach}>
            <View style={[s.dot, { backgroundColor: online ? theme.agentDone : theme.textMuted }]} />
            <Text style={s.reachText}>{reachText(computer)}</Text>
          </View>
        </View>
      </View>
      <Heading title={tr('Connection', '连接方式')} />
      <Card lines>
        <Item
          icon="Wifi"
          title={wayText('direct')}
          detail={
            computer.near.length
              ? tr('Used by itself on the same network', '在同一网络时自动使用')
              : tr('This Karas is too old for it', '电脑上的 Karas 版本太旧，还不支持')
          }
          end={online && computer.way === 'direct' && used}
        />
        <Item
          icon="Server"
          title={wayText('relay')}
          detail={`${computer.binding.server.replace(/^https?:\/\//, '')} · ${tr('encrypted end to end', '内容端到端加密')}`}
          end={online && computer.way === 'relay' && used}
        />
      </Card>
      {!!home?.bots.length && (
        <>
          <Heading title={tr('Bots', '机器人')} count={home.bots.length} />
          <Card>
            {home.bots.map((bot) => (
              <BotLine key={bot.id} computer={computer} home={home} bot={bot} />
            ))}
          </Card>
        </>
      )}
      {sessions.length > 0 && (
        <>
          <Heading title={tr('Sessions', '会话')} count={sessions.length} />
          <Card>
            {sessions.map((session) => (
              <SessionLine key={session.id} computer={computer} session={session} />
            ))}
          </Card>
        </>
      )}
    </Page>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    list: { paddingHorizontal: 16 },
    gap: { height: 20 },
    id: { flexDirection: 'row', alignItems: 'center', gap: 16, paddingHorizontal: 10, paddingTop: 12 },
    name: { fontSize: 17, lineHeight: 22, fontWeight: '600', color: t.textPrimary },
    reach: { flexDirection: 'row', alignItems: 'center', gap: 6, marginTop: 4 },
    dot: { width: 7, height: 7, borderRadius: 4 },
    reachText: { fontSize: 14, lineHeight: 19, color: t.textSecondary }
  })
