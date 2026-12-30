import { AppRegistry, AppState, Linking, PermissionsAndroid, Platform } from 'react-native'
import { stay } from '../../modules/karas-stay'
import { tr } from '../i18n'
import { go } from '../nav'
import { getSettings, onSettings } from '../settings'
import type { Computer } from './computer'
import { compare, levelOf, type Notice } from './notices'
import type { Home } from './types'

/** Something that is done is only told if nobody looked at it on the computer by then. */
const LOOKED_AT_WITHIN = 4000

// It never ends by itself, as React Native stops everything in the background without a task.
AppRegistry.registerHeadlessTask('KarasStay', () => () => new Promise(() => {}))

/** Whether this phone can tell of anything while the app isn't open. */
export const canStay = !!stay

let computers: Computer[] = []

/** Whether the app stays connected in the background. */
export function stays(): boolean {
  const { notify, notifyBots } = getSettings()
  const wanted = notify !== 'none' || Object.values(notifyBots).some((level) => level !== 'none')
  return canStay && wanted && computers.length > 0
}

let said: string | undefined

/** Starts or ends that, and says how it is. */
export function keepStaying(now: Computer[] = computers): void {
  computers = now
  if (!stay) {
    return
  }
  const names = computers
    .filter((computer) => computer.reach === 'online')
    .map((computer) => computer.home?.computer.replace(/\.local$/, ''))
    .filter(Boolean)
  const list = names.join(tr(', ', '、'))
  const text = !stays() ? undefined : list ? tr(`Connected to ${list}`, `已连接 ${list}`) : tr('Connecting…', '正在连接…')
  if (text !== said) {
    said = text
    void (text ? stay.start(text) : stay.stop())
  }
}

/** After Android ended it, or didn't let it start from the background. */
export function stayAgain(): void {
  said = undefined
  keepStaying()
}

const speak = (): void => stay?.speak(getSettings().language)
speak()
onSettings(() => {
  speak()
  keepStaying()
})

const urlOf = (computer: string, to: Notice['to']): string =>
  `karas://open?computer=${encodeURIComponent(computer)}&${
    'topic' in to ? `topic=${encodeURIComponent(to.topic)}` : `session=${encodeURIComponent(to.session)}`
  }`

/** Tells what is new on a computer, unless the app is open and shows it. */
export function tellNews(computer: Computer, before: Home, now: Home): void {
  if (!stay || AppState.currentState === 'active' || !stays()) {
    return
  }
  const { notify, notifyBots } = getSettings()
  const { tell, over } = compare(before, now, (bot) => levelOf(bot, notify, notifyBots))
  const name = (key: string): string => `${computer.id}/${key}`
  over.forEach((key) => stay!.cancel(name(key)))
  for (const notice of tell) {
    const show = (): void =>
      stay!.notify({
        key: name(notice.key),
        title: notice.title,
        text: notice.text,
        computer: computers.length > 1 ? now.computer.replace(/\.local$/, '') : '',
        url: urlOf(computer.id, notice.to),
        waits: notice.waits,
        quiet: notice.quiet
      })
    if (notice.waits) {
      show()
      continue
    }
    setTimeout(() => {
      const session = computer.home?.sessions.find((s) => `session:${s.id}` === notice.key)
      const unseen = session?.state === 'done' && session.turn > (session.seen ?? 0)
      if (unseen && AppState.currentState !== 'active') {
        show()
      }
    }, LOOKED_AT_WITHIN)
  }
}

/** Whoever opens the app sees all of it there. */
export const forgetNews = (): void => stay?.clear()

/** Asks to be allowed to notify, if that is still to be asked. */
export async function askToNotify(): Promise<boolean> {
  if (Platform.OS === 'android' && Number(Platform.Version) >= 33) {
    await PermissionsAndroid.request(PermissionsAndroid.PERMISSIONS.POST_NOTIFICATIONS!)
  }
  return !!stay?.isAllowed()
}

/** Goes where a tapped notification leads. */
function follow(url?: string | null): void {
  const query = url?.startsWith('karas://open?') ? new Map(
    url.slice(url.indexOf('?') + 1).split('&').map((part) => part.split('=').map(decodeURIComponent) as [string, string])
  ) : undefined
  const computer = query?.get('computer')
  const [session, topic] = [query?.get('session'), query?.get('topic')]
  if (computer && session) {
    go('Chat', { computer, session })
  } else if (computer && topic) {
    go('Topic', { computer, topic })
  }
}

/** To be called once pages can be opened. */
export function followLinks(): void {
  void Linking.getInitialURL().then(follow)
  Linking.addEventListener('url', ({ url }) => follow(url))
}
