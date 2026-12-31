import Constants from 'expo-constants'
import { useSyncExternalStore } from 'react'
import { AppState } from 'react-native'
import { z } from 'zod'
import { updates, type Code } from '../modules/karas-updates'
import { keep, load } from './disk'
import { tr } from './i18n'
import { getSettings } from './settings'

const LATEST = 'https://api.github.com/repos/Rinai-R/karas/releases/latest'
const LOOK_EVERY = 6 * 3600_000
/** After a look that didn't get through. A phone often opens the app before its network is back. */
const LOOK_AGAIN = 10 * 60_000
/** Whoever stays longer in Android's settings has something else in mind. */
const COMES_BACK_WITHIN = 10 * 60_000

export const VERSION = Constants.expoConfig?.version ?? ''

export type Release = {
  version: string
  /** Where people can read about it. */
  page: string
  /** What is new in it, in Markdown. */
  text: string
  apk: string
  size: number
  sha256: string
}

/** As the Mac has them in `updates.rs`. Here nothing is downloaded before the user wants it. */
export type Update =
  | { is: 'unknown' | 'looking' | 'latest' }
  | { is: 'out'; release: Release }
  /** Android has to allow it first. */
  | { is: 'asking'; release: Release }
  | { is: 'fetching'; release: Release; got: number }
  | { is: 'ready'; release: Release; file: string }
  /** Without a release it is the look for one that failed. */
  | { is: 'failed'; why: string; release?: Release }

/** Whether the app can be replaced by a newer one from here. */
export const canUpdate = !!updates

export function isNewer(version: string, than: string): boolean {
  const [a, b] = [version, than].map((text) => (/^\d+(\.\d+)*$/.test(text) ? text.split('.').map(Number) : []))
  if (!a!.length || !b!.length) {
    return false
  }
  const at = a!.findIndex((part, index) => part !== (b![index] ?? 0))
  return at >= 0 && a![at]! > (b![at] ?? 0)
}

const Said = z.object({
  tag_name: z.string(),
  html_url: z.string(),
  body: z.string().nullish(),
  assets: z.array(
    z.object({ name: z.string(), size: z.number(), digest: z.string().nullish(), browser_download_url: z.string() })
  )
})

/** Reads what GitHub says of a release. Nothing, if it has no app for this phone that can be checked. */
export function releaseOf(said: unknown): Release | undefined {
  const release = Said.safeParse(said).data
  const apk = release?.assets.find((asset) => asset.name === 'Karas-Android.apk')
  const sha256 = /^sha256:([0-9a-f]{64})$/.exec(apk?.digest ?? '')?.[1]
  if (!release || !apk || !sha256 || apk.size <= 0) {
    return undefined
  }
  return {
    version: release.tag_name.replace(/^v/, ''),
    page: release.html_url,
    text: release.body ?? '',
    apk: apk.browser_download_url,
    size: apk.size,
    sha256
  }
}

type Kept = {
  /** When was looked last. */
  at: number
  /** That look got no answer. */
  broke?: boolean
  /** The newer one that was found then. */
  release?: Release
  /** When Android's settings were opened. It may end the app over what is changed there. */
  asked?: number
}

let kept: Kept = { at: 0, ...load<Kept>('updates') }
let update: Update = { is: 'unknown' }
/** Counts the downloads, to tell what comes from one that was cancelled. */
let run = 0
/** Whether the installer is still to be opened for what was downloaded. */
let opens = false
let openedAt = 0
let watching = 0
const listeners = new Set<() => void>()

function note(change: Partial<Kept>): void {
  kept = { ...kept, ...change }
  keep('updates', kept)
}

function set(next: Update): void {
  update = next
  listeners.forEach((listen) => listen())
}

type UnderWay = Extract<Update, { is: 'asking' | 'fetching' | 'ready' }>
const underWay = (): UnderWay | undefined =>
  update.is === 'asking' || update.is === 'fetching' || update.is === 'ready' ? update : undefined

const codeOf = (error: unknown): string | undefined => (error as { code?: string } | undefined)?.code

function whyOf(error: unknown): string {
  const whys: Record<Code, string> = {
    BUSY: tr('GitHub takes no more questions from this network for now. Try again in an hour.', 'GitHub 暂时不接受这个网络的请求，请一小时后再试。'),
    ROOM: tr('There is not enough room on the phone.', '手机空间不足。'),
    WRONG: tr('The download isn’t the file that was released, so it was deleted.', '下载的文件和发布的不一致，已删除。'),
    FOREIGN: tr('The download isn’t from Karas, so it was deleted.', '下载的文件不是 Karas 发布的，已删除。'),
    VERSION: tr('The download is another version, so it was deleted.', '下载的是另一个版本，已删除。')
  }
  return whys[codeOf(error) as Code] ?? tr('GitHub can’t be reached, or the connection broke.', '连不上 GitHub，或者连接中断了。')
}

/** The look that is under way, and whether the user waits for it. */
let looking: { asked: boolean } | undefined

/** Looks for a newer version. Unless it was `asked` for, nothing is said if that fails. */
export async function look(asked: boolean): Promise<void> {
  if (!updates || underWay()) {
    return
  }
  if (asked) {
    set({ is: 'looking' })
  }
  if (looking) {
    looking.asked ||= asked
    return
  }
  const mine = (looking = { asked })
  // Until there is an answer, as the app may be ended before.
  note({ at: Date.now(), broke: true })
  const found = await ask(updates, mine)
  looking = undefined
  // The user may have gone on with what was known before.
  if (found && !underWay()) {
    if (found.is !== 'failed') {
      note({ release: found.is === 'out' ? found.release : undefined })
    }
    set(found)
  }
}

async function ask(native: NonNullable<typeof updates>, look: { asked: boolean }): Promise<Update | undefined> {
  try {
    const said = await native.ask(LATEST)
    note({ broke: false })
    const release = releaseOf(JSON.parse(said))
    if (release) {
      return isNewer(release.version, VERSION) ? { is: 'out', release } : { is: 'latest' }
    }
    return look.asked
      ? { is: 'failed', why: tr('The latest release has no app for this phone.', '最新版本没有适用于这台手机的安装包。') }
      : undefined
  } catch (error) {
    console.warn('no look for updates', error)
    if (codeOf(error) === 'BUSY') {
      note({ broke: false })
    }
    return look.asked ? { is: 'failed', why: whyOf(error) } : undefined
  }
}

/** Gets the new version, once Android allows to install it. */
export function start(): void {
  if (!updates || (update.is !== 'out' && update.is !== 'failed') || !update.release) {
    return
  }
  if (updates.isAllowed()) {
    void fetchIt(update.release, update.is === 'failed')
  } else {
    set({ is: 'asking', release: update.release })
  }
}

export function askAndroid(): void {
  note({ asked: Date.now() })
  updates?.askAllowed()
}

/** `anew` asks GitHub again first: what failed may have been replaced by now. */
async function fetchIt(release: Release, anew = false): Promise<void> {
  const mine = ++run
  updates!.clear(mine)
  set({ is: 'fetching', release, got: 0 })
  try {
    if (anew) {
      const now = await updates!.ask(LATEST).then((said) => releaseOf(JSON.parse(said)), () => undefined)
      if (mine !== run) {
        return
      }
      if (now && isNewer(now.version, VERSION)) {
        release = now
        note({ release })
        set({ is: 'fetching', release, got: 0 })
      }
    }
    const file = await updates!.fetch(mine, release.apk, release.size, release.sha256, release.version)
    if (mine === run) {
      opens = true
      set({ is: 'ready', release, file })
      openIfWatched()
    }
  } catch (error) {
    if (mine === run) {
      console.warn('no update', error)
      set({ is: 'failed', why: whyOf(error), release })
    }
  }
}

/** The installer opens by itself only over the page the user waits at. */
function openIfWatched(): void {
  if (opens && watching && AppState.currentState === 'active') {
    install()
  }
}

/** Opens Android's installer. When that is done, this app is gone. */
export function install(): void {
  // A second tap would open it twice.
  if (update.is === 'ready' && Math.abs(Date.now() - openedAt) > 1000) {
    openedAt = Date.now()
    opens = false
    updates!.install(update.file)
  }
}

/** Stops wherever it is, and deletes what was downloaded. */
export function cancel(): void {
  const stopped = underWay()
  if (stopped) {
    updates!.clear(++run)
    set({ is: 'out', release: stopped.release })
  }
}

/** While the page about updates is open. */
export function watch(): () => void {
  watching++
  openIfWatched()
  return () => void watching--
}

function comeToFront(): void {
  if (kept.asked) {
    note({ asked: undefined })
    if (update.is === 'asking') {
      if (updates!.isAllowed()) {
        void fetchIt(update.release)
      } else {
        cancel()
      }
    }
  }
  openIfWatched()
  if (getSettings().updates && Math.abs(Date.now() - kept.at) >= (kept.broke ? LOOK_AGAIN : LOOK_EVERY)) {
    void look(false)
  }
}

/** To be called once, when the app starts. */
export function openUpdates(): void {
  if (!updates) {
    return
  }
  // What an update left that was installed, or ended with the app.
  updates.clear(run)
  const { release, asked = 0 } = kept
  if (release && isNewer(release.version, VERSION)) {
    update = { is: Math.abs(Date.now() - asked) < COMES_BACK_WITHIN ? 'asking' : 'out', release }
  }
  updates.addListener('progress', (event) => {
    if (event.run === run && update.is === 'fetching') {
      set({ ...update, got: event.got })
    }
  })
  AppState.addEventListener('change', (state) => state === 'active' && comeToFront())
  if ((AppState.currentState ?? 'active') === 'active') {
    comeToFront()
  }
}

/** Whether an update went on when the app started, as Android had ended it. */
export const wentOn = (): boolean => !!underWay()

const listen = (on: () => void): (() => void) => {
  listeners.add(on)
  return () => listeners.delete(on)
}

export const useUpdate = (): Update => useSyncExternalStore(listen, () => update)

/** What there is to say about it. */
export function textOf(update: Update): string | undefined {
  switch (update.is) {
    case 'unknown':
      return undefined
    case 'looking':
      return tr('Looking for updates…', '正在检查更新…')
    case 'latest':
      return tr('Up to date', '已是最新')
    case 'fetching':
      return tr(`Downloading Karas ${update.release.version}…`, `正在下载 Karas ${update.release.version}…`)
    case 'ready':
      return tr(`Karas ${update.release.version} is ready`, `Karas ${update.release.version} 已就绪`)
    case 'failed':
      return tr('The update failed', '更新失败')
    default:
      return tr(`Karas ${update.release.version} is out`, `Karas ${update.release.version} 已发布`)
  }
}

/** What the user should hear of without asking. */
export const newsOf = (update: Update): string | undefined =>
  'release' in update && update.release ? textOf(update) : undefined
