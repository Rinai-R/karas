import { useEffect, useState } from 'react'
import { Image, StyleSheet, Text, View } from 'react-native'
import Svg, { Circle, SvgXml } from 'react-native-svg'
import type { Computer } from '../desk/computer'
import type { BotLook } from '../desk/types'
import { useTheme } from '../theme'
import { AGENTS } from './drawings'
import { Icon } from './icon'
import { MASCOTS } from './mascots'

export type Mark = 'asks' | 'failed' | 'working' | undefined

/** What waits for the user, wherever it shows. No words or counts beside it. */
export function Waits() {
  const theme = useTheme()
  return <View style={[styles.waits, { backgroundColor: theme.agentQuestion }]} />
}

function MarkDot({ mark }: { mark: Mark }) {
  const theme = useTheme()
  if (!mark) {
    return null
  }
  const ground = { borderColor: theme.bgPanel, backgroundColor: theme.bgPanel }
  if (mark === 'working') {
    return (
      <View style={[styles.mark, ground]}>
        <Svg width={10} height={10} viewBox="0 0 10 10">
          <Circle
            cx={5}
            cy={5}
            r={3.6}
            stroke={theme.agentWorking}
            strokeWidth={2}
            strokeDasharray="2.2 1.57"
            fill="none"
          />
        </Svg>
      </View>
    )
  }
  const color = mark === 'asks' ? theme.agentQuestion : theme.statusRed
  return <View style={[styles.mark, ground, { backgroundColor: color }]} />
}

export function AgentIcon({ agent, size = 18 }: { agent: string; size?: number }) {
  const theme = useTheme()
  const xml = AGENTS[agent]
  return xml ? (
    <SvgXml xml={xml} width={size} height={size} color={theme.textSecondary} />
  ) : (
    <Icon name="Bot" size={size} color={theme.textSecondary} />
  )
}

export function AgentFace({ agent, mark, round }: { agent: string; mark?: Mark; round?: number }) {
  const theme = useTheme()
  const size = round ?? 32
  const shape = {
    width: size,
    height: size,
    borderRadius: round ? round / 2 : 10,
    backgroundColor: round ? theme.bgRaised : theme.iconWellFill
  }
  return (
    <View>
      <View style={[styles.tile, shape]}>
        <AgentIcon agent={agent} size={round ? size * 0.56 : 18} />
      </View>
      <MarkDot mark={mark} />
    </View>
  )
}

/** Pictures of bots, by computer and bot, once they were asked for. */
const photos = new Map<string, Promise<string | undefined>>()

function usePhoto(computer: Computer, bot: BotLook): string | undefined {
  const [photo, setPhoto] = useState<string>()
  const online = computer.reach === 'online'
  useEffect(() => {
    if (!bot.photo || !online) {
      return
    }
    const key = `${computer.id}/${bot.id}`
    let asked = photos.get(key)
    if (!asked) {
      asked = computer.ask<{ photo: string }>('bot.photo', { id: bot.id }).then(
        (answer) => answer.photo,
        () => {
          photos.delete(key)
          return undefined
        }
      )
      photos.set(key, asked)
    }
    let wanted = true
    void asked.then((found) => wanted && setPhoto(found))
    return () => {
      wanted = false
    }
  }, [computer, bot.id, bot.photo, online])
  return bot.photo ? photo : undefined
}

export function Mascot({ name, size }: { name: string; size: number }) {
  return <Image source={MASCOTS[name]} style={{ width: size, height: size, borderRadius: size / 2 }} />
}

export function BotFace({
  computer,
  bot,
  size = 32,
  mark
}: {
  computer: Computer
  bot: BotLook
  size?: number
  mark?: Mark
}) {
  const photo = usePhoto(computer, bot)
  const round = { width: size, height: size, borderRadius: size / 2 }
  return (
    <View>
      {photo ? (
        <Image source={{ uri: photo }} style={round} />
      ) : MASCOTS[bot.mascot] ? (
        <Mascot name={bot.mascot} size={size} />
      ) : (
        <View style={[styles.tile, round, { backgroundColor: bot.color || '#8fa3b8' }]}>
          <Text style={{ fontSize: size * 0.46, fontWeight: '600', color: '#141922' }}>{bot.glyph}</Text>
        </View>
      )}
      <MarkDot mark={mark} />
    </View>
  )
}

const styles = StyleSheet.create({
  tile: { alignItems: 'center', justifyContent: 'center', overflow: 'hidden' },
  waits: { width: 9, height: 9, borderRadius: 5 },
  mark: {
    position: 'absolute',
    right: -4,
    bottom: -3,
    width: 14,
    height: 14,
    borderRadius: 7,
    borderWidth: 2,
    alignItems: 'center',
    justifyContent: 'center'
  }
})
