import { useEffect, useState } from 'react'
import { AppState, ScrollView, StyleSheet, Text, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { stay } from '../../modules/karas-stay'
import { useComputers } from '../desk/desks'
import { askToNotify, canStay } from '../desk/stay'
import { tr } from '../i18n'
import { setSettings, useSettings, type Appearance, type Language, type Notify, type TextSize } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { Pills } from '../ui/basics'
import { canDictate } from '../ui/dictation'
import { Icon, type IconName } from '../ui/icon'
import { Card, Heading, Item } from '../ui/list'
import { closeSheet, openSheet, toast } from '../ui/sheet'
import { newsOf, useUpdate, VERSION } from '../updates'
import { openAbout } from './about'
import { nameOf, reachText } from './sheets'

const looks = (): { value: Appearance; label: string }[] => [
  { value: 'system', label: tr('Like the phone', '跟随系统') },
  { value: 'dark', label: tr('Dark', '深色') },
  { value: 'light', label: tr('Light', '浅色') }
]

const sizes = (): { value: TextSize; label: string }[] => [
  { value: 'small', label: tr('Small', '小') },
  { value: 'normal', label: tr('Normal', '标准') },
  { value: 'large', label: tr('Large', '大') }
]

const languages = (): { value: Language; label: string }[] => [
  { value: '', label: tr('Like the phone', '跟随系统') },
  { value: 'zh', label: '简体中文' },
  { value: 'en', label: 'English' }
]

const spoken = (): { value: string; label: string }[] => [
  { value: '', label: tr('Like the phone', '跟随系统') },
  { value: 'cmn-Hans-CN', label: '普通话' },
  { value: 'en-US', label: 'English' }
]

/** One of several things to choose, which closes the sheet it is on. */
function Choices<T extends string>({ icon, items, value, onPick }: {
  icon: IconName
  items: { value: T; label: string }[]
  value: T
  onPick: (value: T) => void
}) {
  const theme = useTheme()
  return (
    <Card lines>
      {items.map((item) => (
        <Item
          key={item.value}
          icon={icon}
          title={item.label}
          chevron={false}
          end={item.value === value && <Icon name="Check" size={18} color={theme.actionText} />}
          onPress={() => {
            onPick(item.value)
            closeSheet()
          }}
        />
      ))}
    </Card>
  )
}

function AppearanceSheet() {
  const { appearance } = useSettings()
  return (
    <Choices icon="SunMoon" items={looks()} value={appearance} onPick={(next) => setSettings({ appearance: next })} />
  )
}

function LanguageSheet() {
  const { language } = useSettings()
  return (
    <Choices icon="Languages" items={languages()} value={language} onPick={(next) => setSettings({ language: next })} />
  )
}

export const levels = (): { value: Notify; label: string }[] => [
  { value: 'asks', label: tr('What waits for me', '等我处理时') },
  { value: 'all', label: tr('Also what is done', '等我处理和做完时') },
  { value: 'none', label: tr('Never', '不提醒') }
]

export const levelText = (level: Notify): string => levels().find(({ value }) => value === level)!.label

/** Picks what to be told of, and gets what that takes from Android. */
export function NotifySheet({ value, onPick }: { value: Notify; onPick: (value: Notify) => void }) {
  const s = useStyles(make)
  const [free, setFree] = useState(() => stay?.isUnrestricted() ?? true)
  useEffect(() => {
    // It is granted over the app.
    const back = AppState.addEventListener('change', () => setFree(stay?.isUnrestricted() ?? true))
    return () => back.remove()
  }, [])
  const pick = async (next: Notify): Promise<void> => {
    onPick(next)
    if (next !== 'none' && !(await askToNotify())) {
      toast(tr('Allow notifications for Karas first.', '请先允许 Karas 发通知。'))
      stay?.openSettings()
    }
  }
  return (
    <>
      <Choices icon="Bell" items={levels()} value={value} onPick={(next) => void pick(next)} />
      {value !== 'none' && !free && (
        <View style={s.gap}>
          <Card>
            <Item
              icon="CircleAlert"
              title={tr('Allow it while the phone sleeps', '允许在息屏后运行')}
              detail={tr('Without it, notifications may come late', '不允许的话，提醒可能会晚到')}
              onPress={() => stay?.askUnrestricted()}
            />
          </Card>
        </View>
      )}
      <Text style={s.note}>
        {tr(
          'Karas stays connected in the background for this, which takes some battery. Nothing goes through a push service.',
          'Karas 会在后台保持连接，会多耗一点电。内容不经过任何推送服务。'
        )}
      </Text>
    </>
  )
}

function TalkSheet() {
  const s = useStyles(make)
  const { textSize, steps } = useSettings()
  return (
    <>
      <Text style={s.head}>{tr('Text size', '文字大小')}</Text>
      <Pills items={sizes()} value={textSize} onPick={(next) => setSettings({ textSize: next })} />
      <Text style={s.head}>{tr('What it did', '执行步骤')}</Text>
      <Pills
        items={[
          { value: 'line', label: tr('In one line', '合成一行') },
          { value: 'list', label: tr('One by one', '逐条列出') }
        ]}
        value={steps ? 'list' : 'line'}
        onPick={(next) => setSettings({ steps: next === 'list' })}
      />
    </>
  )
}

function SpeechSheet() {
  const s = useStyles(make)
  const { speech } = useSettings()
  const able = canDictate()
  return (
    <>
      {able && (
        <Choices icon="Mic" items={spoken()} value={speech} onPick={(next) => setSettings({ speech: next })} />
      )}
      <Text style={s.note}>
        {able
          ? tr(
              'Tap the microphone beside an empty message and speak. The phone’s own speech recognition writes it down, and may send it to whoever makes that.',
              '消息框空着时，点右边的麦克风就能说。识别用的是手机自带的服务，语音可能会传给它的提供方。'
            )
          : tr(
              'This phone has no speech recognition. Your keyboard may have a microphone of its own.',
              '这台手机没有语音识别服务，可以用输入法自带的语音输入。'
            )}
      </Text>
    </>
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

function NotifyAll() {
  const { notify } = useSettings()
  return <NotifySheet value={notify} onPick={(next) => setSettings({ notify: next })} />
}

export function Settings() {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  const { appearance, language, notify, textSize, speech } = useSettings()
  const update = useUpdate()
  const look = looks().find(({ value }) => value === appearance)?.label
  return (
    <ScrollView
      contentContainerStyle={[s.list, { paddingBottom: insets.bottom + 112 }]}
      showsVerticalScrollIndicator={false}
    >
      <Heading title={tr('Look and use', '外观与交互')} />
      <Card lines>
        <Item
          icon="SunMoon"
          title={tr('Appearance', '外观')}
          end={look}
          onPress={() => openSheet(tr('Appearance', '外观'), <AppearanceSheet />)}
        />
        <Item
          icon="Languages"
          title={tr('Language', '语言')}
          end={languages().find(({ value }) => value === language)?.label}
          onPress={() => openSheet(tr('Language', '语言'), <LanguageSheet />)}
        />
        {canStay && (
          <Item
            icon="Bell"
            title={tr('Notifications', '通知')}
            end={levelText(notify)}
            onPress={() => openSheet(tr('Notifications', '通知'), <NotifyAll />)}
          />
        )}
        <Item
          icon="Mic"
          title={tr('Dictation', '语音')}
          end={spoken().find(({ value }) => value === speech)?.label}
          onPress={() => openSheet(tr('Dictation', '语音'), <SpeechSheet />)}
        />
        <Item
          icon="MessageSquare"
          title={tr('Conversations', '聊天')}
          end={sizes().find(({ value }) => value === textSize)?.label}
          onPress={() => openSheet(tr('Conversations', '聊天'), <TalkSheet />)}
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
          detail={newsOf(update)}
          end={VERSION}
          onPress={openAbout}
        />
      </Card>
    </ScrollView>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    list: { paddingHorizontal: 16 },
    gap: { marginTop: 14 },
    head: { marginTop: 10, marginBottom: 8, marginHorizontal: 8, fontSize: 13, fontWeight: '500', color: t.textSecondary },
    note: { marginHorizontal: 10, marginTop: 14, fontSize: 13, lineHeight: 19, color: t.textSecondary }
  })
