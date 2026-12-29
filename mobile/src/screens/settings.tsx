import Constants from 'expo-constants'
import { useState } from 'react'
import { Linking, ScrollView, StyleSheet } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { useComputers } from '../desk/desks'
import { tr } from '../i18n'
import { setSettings, useSettings, type Appearance } from '../settings'
import { useTheme } from '../theme'
import { Icon } from '../ui/icon'
import { Card, Heading, Item } from '../ui/list'
import { closeSheet, openSheet } from '../ui/sheet'
import { nameOf, reachText } from './sheets'

const looks = (): { value: Appearance; label: string }[] => [
  { value: 'system', label: tr('Like the phone', '跟随系统') },
  { value: 'dark', label: tr('Dark', '深色') },
  { value: 'light', label: tr('Light', '浅色') }
]

function AppearanceSheet() {
  const theme = useTheme()
  const { appearance } = useSettings()
  return (
    <Card lines>
      {looks().map(({ value, label }) => (
        <Item
          key={value}
          icon="SunMoon"
          title={label}
          chevron={false}
          end={appearance === value && <Icon name="Check" size={18} color={theme.actionText} />}
          onPress={() => {
            setSettings({ appearance: value })
            closeSheet()
          }}
        />
      ))}
    </Card>
  )
}

/** Tells how each computer is doing, and connects again. */
function Troubleshoot() {
  const computers = useComputers()
  const [asked, setAsked] = useState(false)
  return (
    <Card lines>
      {computers.map((computer) => (
        <Item key={computer.id} icon="Laptop" title={nameOf(computer)} detail={reachText(computer)} />
      ))}
      <Item
        icon="RefreshCw"
        title={asked ? tr('Connecting again…', '正在重新连接…') : tr('Connect to all again', '全部重新连接')}
        chevron={false}
        onPress={() => {
          setAsked(true)
          computers.forEach((computer) => computer.reconnect())
        }}
      />
    </Card>
  )
}

export function Settings() {
  const insets = useSafeAreaInsets()
  const { appearance } = useSettings()
  const look = looks().find(({ value }) => value === appearance)?.label
  return (
    <ScrollView
      contentContainerStyle={[styles.list, { paddingBottom: insets.bottom + 112 }]}
      showsVerticalScrollIndicator={false}
    >
      <Heading title={tr('Look', '外观')} />
      <Card>
        <Item
          icon="SunMoon"
          title={tr('Appearance', '外观')}
          end={look}
          onPress={() => openSheet(tr('Appearance', '外观'), <AppearanceSheet />)}
        />
      </Card>
      <Heading title={tr('System', '系统')} />
      <Card lines>
        <Item
          icon="Wrench"
          title={tr('Connections', '连接状态')}
          onPress={() => openSheet(tr('Connections', '连接状态'), <Troubleshoot />)}
        />
        <Item
          icon="Info"
          title={tr('About Karas', '关于 Karas')}
          end={Constants.expoConfig?.version}
          onPress={() => void Linking.openURL('https://github.com/Rinai-R/karas')}
        />
      </Card>
    </ScrollView>
  )
}

const styles = StyleSheet.create({ list: { paddingHorizontal: 16 } })
