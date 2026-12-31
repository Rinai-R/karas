import { beforeEach, expect, it, vi } from 'vitest'

const disk = new Map<string, string>()
vi.mock('./disk', () => ({
  load: (name: string) => (disk.has(name) ? JSON.parse(disk.get(name)!) : undefined),
  keep: (name: string, value: unknown) => void disk.set(name, JSON.stringify(value))
}))
const app = vi.hoisted(() => ({ version: '0.3.2', state: 'active', change: (_: string) => {} }))
vi.mock('expo-constants', () => ({ default: { expoConfig: { get version() { return app.version } } } }))
vi.mock('expo-localization', () => ({ getLocales: () => [{ languageCode: 'en' }], useLocales: () => [] }))
vi.mock('react-native', () => ({
  AppState: {
    get currentState() { return app.state },
    addEventListener: (_: string, on: (state: string) => void) => void (app.change = on)
  }
}))
const native = vi.hoisted(() => ({
  ask: vi.fn(),
  fetch: vi.fn(),
  clear: vi.fn(),
  isAllowed: vi.fn(),
  askAllowed: vi.fn(),
  install: vi.fn(),
  addListener: vi.fn()
}))
vi.mock('../modules/karas-updates', () => ({ updates: native }))

const SHA = 'a'.repeat(64)
const release = (version: string, change: object = {}) => ({
  tag_name: `v${version}`,
  html_url: 'https://page',
  body: 'New things',
  assets: [
    { name: 'Karas-macOS-arm64.zip', size: 1, digest: `sha256:${SHA}`, browser_download_url: 'https://zip' },
    { name: 'Karas-Android.apk', size: 41, digest: `sha256:${SHA}`, browser_download_url: 'https://apk', ...change }
  ]
})
const says = (said: object) => native.ask.mockResolvedValue(JSON.stringify(said))
const settled = () => new Promise((done) => setTimeout(done))

/** The app as it is after it was opened, and what it says about updates. */
async function open() {
  vi.resetModules()
  const updates = await import('./updates')
  const { setSettings } = await import('./settings')
  // Without a component, the hook's store is read as React would.
  const react = await import('react')
  vi.spyOn(react, 'useSyncExternalStore').mockImplementation((_, get) => get())
  updates.openUpdates()
  await settled()
  const state = () => updates.useUpdate()
  return { ...updates, setSettings, state }
}
vi.mock('react', async (real) => ({ ...(await real<typeof import('react')>()) }))

const leave = () => { app.state = 'background'; app.change('background') }
const comeBack = async () => { app.state = 'active'; app.change('active'); await settled() }

/** A download that ends when it is told to. */
function held() {
  const ends: { done: (file: string) => void; fail: (error: Error) => void }[] = []
  native.fetch.mockImplementation(() => new Promise((done, fail) => ends.push({ done, fail })))
  return ends
}

beforeEach(() => {
  disk.clear()
  vi.resetAllMocks()
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  Object.assign(app, { version: '0.3.2', state: 'active' })
  native.isAllowed.mockReturnValue(true)
  says(release('0.4.0'))
})

it('compares versions as numbers', async () => {
  const { isNewer } = await open()
  for (const [version, than] of [['0.10.0', '0.9.3'], ['1.0', '0.9.3'], ['0.3.2.1', '0.3.2']] as const) {
    expect(isNewer(version, than), version).toBe(true)
  }
  for (const old of ['0.9.3', '0.9.3.0', '0.9.2', '0.10.0-beta', '', 'next', '0.9']) {
    expect(isNewer(old, '0.9.3'), old).toBe(false)
  }
})

it('takes no release without an app for this phone or without its digest', async () => {
  const { releaseOf, state, look } = await open()
  expect(releaseOf(release('0.4.0'))).toMatchObject({ version: '0.4.0', apk: 'https://apk', size: 41, sha256: SHA })
  const bad = [
    { ...release('0.4.0'), assets: [] },
    release('0.4.0', { digest: null }),
    release('0.4.0', { digest: `md5:${SHA}` }),
    release('0.4.0', { size: 0 }),
    release('0.4.0', { browser_download_url: undefined }),
    { message: 'Not Found' },
    null
  ]
  bad.forEach((said) => expect(releaseOf(said)).toBeUndefined())
  says(bad[1]!)
  await look(true)
  expect(state()).toMatchObject({ is: 'failed', why: expect.stringContaining('no app for this phone') })
})

it('looks at most every six hours, unless asked or told not to', async () => {
  const { state, look, setSettings } = await open()
  expect(state()).toMatchObject({ is: 'out', release: { version: '0.4.0' } })
  const again = await open()
  expect(again.state(), 'it is still known after a restart').toMatchObject({ is: 'out' })
  leave()
  await comeBack()
  expect(native.ask).toHaveBeenCalledTimes(1)
  await look(true)
  expect(native.ask).toHaveBeenCalledTimes(2)

  vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 6 * 3600_000 + 1)
  setSettings({ updates: false })
  await open()
  expect(native.ask).toHaveBeenCalledTimes(2)
  setSettings({ updates: true })
  await open()
  expect(native.ask).toHaveBeenCalledTimes(3)
  vi.mocked(Date.now).mockRestore()
})

it('is silent while offline, and says so when asked', async () => {
  native.ask.mockRejectedValue(new Error('offline'))
  const { state, look } = await open()
  expect(state()).toEqual({ is: 'unknown' })
  await look(true)
  expect(state()).toMatchObject({ is: 'failed', why: expect.stringContaining('can’t be reached') })
  native.ask.mockRejectedValue(Object.assign(new Error('403'), { code: 'BUSY' }))
  await look(true)
  expect(state()).toMatchObject({ is: 'failed', why: expect.stringContaining('in an hour') })
})

it('looks again soon after it was offline, but not after GitHub refused', async () => {
  const clock = vi.spyOn(Date, 'now')
  const start = Date.now()
  const backAfter = async (minutes: number) => {
    clock.mockReturnValue(start + minutes * 60_000)
    leave()
    await comeBack()
  }
  native.ask.mockRejectedValue(new Error('offline'))
  const { state } = await open()
  await backAfter(9)
  expect(native.ask).toHaveBeenCalledTimes(1)
  native.ask.mockRejectedValue(Object.assign(new Error('403'), { code: 'BUSY' }))
  await backAfter(11)
  expect(native.ask).toHaveBeenCalledTimes(2)
  says(release('0.4.0'))
  await backAfter(60)
  expect(native.ask, 'GitHub refused').toHaveBeenCalledTimes(2)
  expect(state()).toEqual({ is: 'unknown' })

  disk.clear()
  native.ask.mockRejectedValue(new Error('offline'))
  const again = await open()
  says(release('0.4.0'))
  await backAfter(71)
  expect(again.state()).toMatchObject({ is: 'out', release: { version: '0.4.0' } })
  clock.mockRestore()
})

it('never looks twice at once, and tells whoever asks meanwhile', async () => {
  let fail = (_: Error): void => {}
  native.ask.mockImplementation(() => new Promise((_, reject) => (fail = reject)))
  const { state, look } = await open()
  const clock = vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 7 * 3600_000)
  await comeBack()
  await comeBack()
  expect(state(), 'it is silent').toEqual({ is: 'unknown' })
  await look(true)
  expect(state()).toEqual({ is: 'looking' })
  expect(native.ask).toHaveBeenCalledTimes(1)
  fail(new Error('offline'))
  await settled()
  expect(state()).toMatchObject({ is: 'failed' })
  clock.mockRestore()
})

it('downloads once after two taps, and installs it once', async () => {
  const ends = held()
  const { state, start, watch, install } = await open()
  expect(native.fetch, 'nothing before a tap').not.toHaveBeenCalled()
  watch()
  start()
  start()
  expect(native.fetch).toHaveBeenCalledTimes(1)
  expect(native.fetch).toHaveBeenCalledWith(1, 'https://apk', 41, SHA, '0.4.0')
  ends[0]!.done('/new.apk')
  await settled()
  expect(state()).toMatchObject({ is: 'ready' })
  install()
  expect(native.install).toHaveBeenCalledTimes(1)
})

it('ignores what comes from a download that was cancelled', async () => {
  const ends = held()
  const { state, start, cancel } = await open()
  start()
  cancel()
  expect(state()).toMatchObject({ is: 'out' })
  expect(native.clear).toHaveBeenLastCalledWith(2)
  start()
  ends[0]!.fail(new Error('cancelled'))
  await settled()
  expect(state()).toMatchObject({ is: 'fetching' })
  cancel()
  ends[1]!.done('/late.apk')
  await settled()
  expect(state()).toMatchObject({ is: 'out' })
  expect(native.install).not.toHaveBeenCalled()
})

it('says why a download is refused, and tries again', async () => {
  const ends = held()
  const { state, start } = await open()
  start()
  ends[0]!.fail(Object.assign(new Error('sha256'), { code: 'WRONG' }))
  await settled()
  expect(state()).toMatchObject({ is: 'failed', why: expect.stringContaining('isn’t the file') })
  // The file was replaced meanwhile.
  says(release('0.4.0', { digest: `sha256:${'b'.repeat(64)}` }))
  start()
  start()
  await settled()
  expect(state()).toMatchObject({ is: 'fetching' })
  expect(native.fetch).toHaveBeenCalledTimes(2)
  expect(native.fetch).toHaveBeenLastCalledWith(2, 'https://apk', 41, 'b'.repeat(64), '0.4.0')

  ends[1]!.fail(new Error('the connection broke'))
  await settled()
  native.ask.mockRejectedValue(Object.assign(new Error('403'), { code: 'BUSY' }))
  start()
  await settled()
  expect(native.fetch, 'with what is known').toHaveBeenLastCalledWith(3, 'https://apk', 41, 'b'.repeat(64), '0.4.0')
})

it('opens the installer only over the page the user waits at', async () => {
  const ends = held()
  const { state, start, watch } = await open()
  watch()()
  start()
  ends[0]!.done('/new.apk')
  await settled()
  expect(native.install, 'the page was closed').not.toHaveBeenCalled()
  watch()
  expect(native.install).toHaveBeenCalledTimes(1)
  leave()
  await comeBack()
  expect(native.install, 'the user said no to Android').toHaveBeenCalledTimes(1)
  expect(state()).toMatchObject({ is: 'ready' })
})

it('waits with the installer until the app is back in front', async () => {
  const ends = held()
  const { start, watch } = await open()
  watch()
  start()
  leave()
  ends[0]!.done('/new.apk')
  await settled()
  expect(native.install).not.toHaveBeenCalled()
  await comeBack()
  expect(native.install).toHaveBeenCalledTimes(1)
})

it('goes on once Android allows it, also if that ended the app', async () => {
  held()
  native.isAllowed.mockReturnValue(false)
  const first = await open()
  first.start()
  first.askAndroid()
  leave()
  await comeBack()
  expect(first.state(), 'refused').toMatchObject({ is: 'out' })
  expect(native.fetch).not.toHaveBeenCalled()

  first.start()
  first.askAndroid()
  native.isAllowed.mockReturnValue(true)
  const second = await open()
  expect(second.wentOn()).toBe(true)
  expect(second.state()).toMatchObject({ is: 'fetching' })
  // Not once more at the next start.
  const third = await open()
  expect(third.state()).toMatchObject({ is: 'out' })
})

it('forgets the release once it is installed', async () => {
  await open()
  app.version = '0.4.0'
  const { state, newsOf } = await open()
  expect(newsOf(state())).toBeUndefined()
  expect(native.clear).toHaveBeenCalled()
})
