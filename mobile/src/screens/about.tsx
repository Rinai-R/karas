import { useEffect } from 'react'
import { Linking, StyleSheet, Text, View } from 'react-native'
import { tr } from '../i18n'
import { setSettings, useSettings } from '../settings'
import { useStyles, type Theme } from '../theme'
import { Button } from '../ui/basics'
import { Card, Item } from '../ui/list'
import { Markdown } from '../ui/markdown'
import { openSheet } from '../ui/sheet'
import {
  askAndroid,
  canUpdate,
  cancel,
  install,
  look,
  start,
  textOf,
  useUpdate,
  VERSION,
  watch,
  wentOn,
  type Update
} from '../updates'

const HOME = 'https://github.com/Rinai-R/karas'

const megabytes = (bytes: number): string => (bytes / 1e6).toFixed(1)

function detailOf(update: Update): string | undefined {
  switch (update.is) {
    case 'unknown':
      return undefined
    case 'out': {
      const size = megabytes(update.release.size)
      return tr(`This phone has ${VERSION}. The download is ${size} MB.`, `这台手机上是 ${VERSION}，下载大小 ${size} MB。`)
    }
    case 'asking':
      return tr(
        'Android wants you to allow Karas to install apps first. Turn it on there and come back, and the update goes on.',
        '安卓要求先允许 Karas 安装应用。在那里打开后回来，更新会接着进行。'
      )
    case 'fetching': {
      const [got, size] = [megabytes(update.got), megabytes(update.release.size)]
      return tr(`${got} of ${size} MB`, `${got} / ${size} MB`)
    }
    case 'ready':
      return tr('Android asks once more. Your computers and settings stay.', '安卓会再确认一次。已配对的电脑和设置都会保留。')
    case 'failed':
      return update.why
    default:
      return `Karas ${VERSION}`
  }
}

function Actions({ update }: { update: Update }) {
  const s = useStyles(make)
  const stop = <Button quiet style={s.button} label={tr('Cancel', '取消')} onPress={cancel} />
  switch (update.is) {
    case 'looking':
      return null
    case 'out':
      return <Button style={s.button} label={tr('Update', '更新')} onPress={start} />
    case 'asking':
      return (
        <>
          {stop}
          <Button style={s.button} label={tr('Open the setting', '去设置')} onPress={askAndroid} />
        </>
      )
    case 'fetching':
      return stop
    case 'ready':
      return (
        <>
          {stop}
          <Button style={s.button} label={tr('Install', '安装')} onPress={install} />
        </>
      )
    default:
      return update.is === 'failed' && update.release ? (
        <Button style={s.button} label={tr('Try again', '重试')} onPress={start} />
      ) : (
        <Button quiet style={s.button} label={tr('Check for Updates', '检查更新')} onPress={() => void look(true)} />
      )
  }
}

function About() {
  const s = useStyles(make)
  const update = useUpdate()
  const { updates } = useSettings()
  useEffect(watch, [])
  const release = 'release' in update ? update.release : undefined
  const detail = detailOf(update)
  return (
    <>
      <View style={s.state}>
        <Text style={s.title} accessibilityLiveRegion="polite">
          {textOf(update) ?? `Karas ${VERSION}`}
        </Text>
        {!!detail && <Text style={s.detail}>{detail}</Text>}
        {update.is === 'fetching' && (
          <View
            style={s.track}
            accessible
            accessibilityRole="progressbar"
            accessibilityValue={{ min: 0, max: 100, now: Math.floor((100 * update.got) / update.release.size) }}
          >
            <View style={[s.done, { width: `${(100 * update.got) / update.release.size}%` }]} />
          </View>
        )}
      </View>
      <View style={s.actions}>
        <Actions update={update} />
      </View>
      <Card lines>
        <Item
          icon="RefreshCw"
          title={tr('Look for updates by itself', '自动检查更新')}
          detail={tr('Downloads only when you tap Update', '点「更新」后才会下载')}
          end={updates ? tr('On', '开') : tr('Off', '关')}
          chevron={false}
          onPress={() => setSettings({ updates: !updates })}
        />
        <Item
          icon="Globe"
          title={release ? tr('This version on GitHub', '在 GitHub 上查看此版本') : tr('Karas on GitHub', 'GitHub 上的 Karas')}
          onPress={() => void Linking.openURL(release?.page ?? HOME)}
        />
      </Card>
      {!!release?.text && (
        <View style={s.news}>
          <Text style={s.head}>{tr('What is new', '更新内容')}</Text>
          <Markdown text={release.text} />
        </View>
      )}
    </>
  )
}

/** What there is about Karas. Where it can't be updated from here, that is its page on the web. */
export function openAbout(): void {
  if (canUpdate) {
    openSheet(tr('About Karas', '关于 Karas'), <About />)
  } else {
    void Linking.openURL(HOME)
  }
}

/** Shows an update that goes on after Android ended the app. To be put after `Overlays`, which has to
 * be there to show it. */
export function GoOn() {
  useEffect(() => {
    if (wentOn()) {
      openAbout()
    }
  }, [])
  return null
}

const make = (t: Theme) =>
  StyleSheet.create({
    state: { paddingHorizontal: 8, paddingTop: 4 },
    title: { fontSize: 20, lineHeight: 26, fontWeight: '600', color: t.textPrimary },
    detail: { marginTop: 4, fontSize: 14, lineHeight: 20, color: t.textSecondary },
    track: { marginTop: 12, height: 6, borderRadius: 3, overflow: 'hidden', backgroundColor: t.composerControl },
    done: { height: 6, borderRadius: 3, backgroundColor: t.actionFill },
    actions: { flexDirection: 'row', gap: 10, marginTop: 14, marginBottom: 16, minHeight: 46 },
    button: { flex: 1 },
    news: { paddingHorizontal: 8, paddingTop: 18 },
    head: { fontSize: 13, fontWeight: '500', color: t.textSecondary }
  })
