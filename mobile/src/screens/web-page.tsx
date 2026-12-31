import { useCallback, useEffect, useMemo, useReducer, useRef, useState, type ComponentRef, type ReactNode } from 'react'
import { BackHandler, Linking, StyleSheet, Text, View } from 'react-native'
import { GestureDetector } from 'react-native-gesture-handler'
import { useReanimatedKeyboardAnimation } from 'react-native-keyboard-controller'
import Animated, { useAnimatedStyle } from 'react-native-reanimated'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { WebView, type WebViewNavigation } from 'react-native-webview'
import type { ShouldStartLoadRequest } from 'react-native-webview/lib/WebViewTypes'
import type { Computer } from '../desk/computer'
import { useComputer } from '../desk/desks'
import { nameOfPage, pageIn, pageTyped, type PageLink } from '../desk/page-link'
import { OpenPage, keepOpened } from '../desk/pages'
import type { Session } from '../desk/types'
import { tr } from '../i18n'
import { nav, type PageProps } from '../nav'
import { useStyles, useTheme, type Theme } from '../theme'
import { Button, Pills, Press } from '../ui/basics'
import { Icon, type IconName } from '../ui/icon'
import { Card, Item } from '../ui/list'
import { Spinner } from '../ui/motion'
import { closeSheet, openSheet, said, toast } from '../ui/sheet'
import { MarkupOver, MarkupPanel, useMarkup } from './markup'
import { openPages } from './pages'
import { openName } from './sheets'

type Width = 'phone' | 'desktop'
const DESKTOP = 1280

/** Lays the page out as wide as on a desktop, or as it wants to be. It runs in the page, and only
 * changes how wide that is. */
const widen = (width: Width, screen: number): string => `(() => {
  const wide = ${width === 'desktop'}
  const put = () => {
    let meta = document.querySelector('meta[name=viewport]')
    if (!meta) {
      if (!wide || !document.head) return
      meta = document.head.appendChild(document.createElement('meta'))
      meta.name = 'viewport'
      meta.dataset.karas = ''
    }
    meta.dataset.karas ??= meta.content
    const scale = ${(screen / DESKTOP).toFixed(4)}
    const content = wide ? 'width=${DESKTOP}, initial-scale=' + scale + ', minimum-scale=' + scale : meta.dataset.karas
    if (meta.content !== content) meta.content = content
  }
  put()
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', put)
})(); true`

/** Somewhere the page wants to go that isn't of the computer, or isn't open. */
type Leads = { url: string; port?: number }

/** What stands in the way of a page, over all of it. */
function Trouble({ text, detail, onRetry }: { text: string; detail?: string; onRetry: () => void }) {
  const s = useStyles(make)
  const theme = useTheme()
  return (
    <View style={s.cover}>
      <Icon name="Globe" size={30} color={theme.textMuted} />
      <Text style={s.trouble} accessibilityLiveRegion="polite">
        {text}
      </Text>
      {!!detail && <Text style={s.detail}>{detail}</Text>}
      <Button label={tr('Try again', '重试')} quiet onPress={onRetry} />
    </View>
  )
}

function Tool({ icon, label, onPress, disabled }: {
  icon: IconName
  label: string
  onPress: () => void
  disabled?: boolean
}) {
  const s = useStyles(make)
  return (
    <Press style={s.tool} onPress={onPress} disabled={disabled} accessibilityLabel={label}>
      <Icon name={icon} size={21} />
    </Press>
  )
}

const sentence = (text: string): string => text.charAt(0).toUpperCase() + text.slice(1) + (/[.。!?]$/.test(text) ? '' : tr('.', '。'))

export function WebPage({ route }: PageProps<'Page'>) {
  const { computer: at, session: id, address } = route.params
  const computer = useComputer(at)
  const session = computer?.home?.sessions.find((one) => one.id === id)
  const page = useMemo(() => pageTyped(address), [address])
  if (!computer || !page) {
    return null
  }
  return <Shown key={address} computer={computer} session={session} id={id} page={page} />
}

function Shown({ computer, session, id, page }: {
  computer: Computer
  session?: Session
  id: string
  page: PageLink
}) {
  const s = useStyles(make)
  const theme = useTheme()
  const insets = useSafeAreaInsets()
  const web = useRef<WebView<object>>(null)
  const [, changed] = useReducer((count: number) => count + 1, 0)
  const [open, setOpen] = useState<OpenPage>()
  const [now, setNow] = useState<WebViewNavigation>()
  /** Why the web view shows nothing of the page. Empty while it is tried again. */
  const [failed, setFailed] = useState<string>()
  /** Android then loads a page of its own, which isn't the one that was wanted. */
  const showsError = useRef(false)
  const fail = (why: string): void => {
    showsError.current = true
    setFailed(why)
  }
  const again = useCallback((load: () => void): void => {
    if (showsError.current) {
      showsError.current = false
      setFailed('')
    }
    load()
  }, [])
  const [width, setWidth] = useState<Width>('phone')
  const [size, setSize] = useState({ width: 0, height: 0 })
  const screen = size.width
  const [leads, setLeads] = useState<Leads>()
  const view = useRef<ComponentRef<typeof View>>(null)
  const name = useCallback((url: string) => shortOf(url, page), [page])
  const markup = useMarkup({ computer, session: id, web, view, size, name })
  const { on: marking, stop: stopMarking } = markup

  useEffect(() => {
    const opened = new OpenPage(computer, id, page, changed)
    setOpen(opened)
    return () => opened.close()
  }, [computer, id, page])

  const online = computer.reach === 'online'
  useEffect(() => {
    if (online) {
      void open?.connect()
    }
  }, [online, open])

  const state = open?.state ?? { at: 'opening' }
  const lost = state.at === 'open' && !!state.lost
  const wasLost = useRef(false)
  useEffect(() => {
    if (wasLost.current && !lost && failed !== undefined) {
      // It failed as the computer was away.
      again(() => web.current?.reload())
    }
    wasLost.current = lost
  }, [lost, failed, again])

  const back = useCallback((): boolean => {
    if (marking) {
      stopMarking()
      return true
    }
    if (!now?.canGoBack) {
      return false
    }
    again(() => web.current?.goBack())
    return true
  }, [now?.canGoBack, again, marking, stopMarking])
  useEffect(() => {
    const pressed = BackHandler.addEventListener('hardwareBackPress', () => nav.getCurrentRoute()?.name === 'Page' && back())
    return () => pressed.remove()
  }, [back])

  const keyboard = useReanimatedKeyboardAnimation()
  // Its height is below zero.
  const lift = useAnimatedStyle(() => ({ paddingBottom: Math.max(-keyboard.height.value, insets.bottom) + 6 }))

  /** Whether the page may go there. Anywhere else is for the browser, if the user wants that. */
  const mayGo = ({ url, isTopFrame }: Pick<ShouldStartLoadRequest, 'url'> & { isTopFrame?: boolean }): boolean => {
    if (/^(?:about|blob|data):/i.test(url)) {
      return true
    }
    const to = pageIn(url)
    if (to && 'port' in to) {
      if (open?.has(to.port)) {
        return true
      }
      if (isTopFrame !== false) {
        setLeads({ url, port: to.port })
      }
      return false
    }
    // A frame within the page, as for a video.
    if (isTopFrame === false && /^https?:/i.test(url)) {
      return true
    }
    setLeads({ url })
    return false
  }

  const heard = (next: WebViewNavigation): void => {
    // Android goes on by itself if it isn't answered in time.
    if (/^https?:/i.test(next.url) && !mayGo({ url: next.url })) {
      web.current?.stopLoading()
      web.current?.goBack()
      return
    }
    setNow(next)
    if (!next.loading) {
      markup.moved(next.url)
    }
    if (session && !next.loading && failed === undefined && state.at === 'open') {
      const there = 'file' in page ? page : (pageIn(next.url) ?? page)
      // A page without a title is called by its address.
      keepOpened(computer.id, session.folder, there, next.url.includes(next.title) ? '' : next.title)
    }
  }

  const retry = (): void => {
    if (state.at !== 'open' || lost) {
      void open?.connect()
    } else {
      again(() => web.current?.reload())
    }
  }

  const allow = async (port: number): Promise<void> => {
    try {
      await open?.allow(port)
      web.current?.reload()
    } catch (error) {
      toast(sentence(said(error)))
    }
  }

  const follow = async (): Promise<void> => {
    if (!leads) {
      return
    }
    setLeads(undefined)
    if (leads.port === undefined) {
      Linking.openURL(leads.url).catch(() => toast(tr('No app opens this', '没有应用能打开它')))
      return
    }
    try {
      await open?.allow(leads.port)
      web.current?.injectJavaScript(`location.href = ${JSON.stringify(leads.url)}; true`)
    } catch (error) {
      toast(said(error))
    }
  }

  const more = (): void =>
    openSheet(
      now?.title || nameOfPage(page),
      <>
        <Card lines>
          <Item
            icon="ChevronRight"
            title={tr('Forward', '前进')}
            chevron={false}
            onPress={() => {
              closeSheet()
              web.current?.goForward()
            }}
          />
          <Item
            icon="Plus"
            title={tr('Let it use another port', '允许它访问另一个端口')}
            detail={tr('Unusual ones aren’t noticed', '不常见的端口不会自动提示')}
            onPress={() =>
              openName(tr('Port on the computer', '电脑上的端口'), '', undefined, async (text) => {
                const port = Number(text)
                if (!Number.isInteger(port) || port < 1 || port > 65535) {
                  throw new Error(tr('That is no port', '这不是端口号'))
                }
                await open?.allow(port)
                web.current?.reload()
              })
            }
          />
        </Card>
        <Text style={s.head}>{tr('Width', '页面宽度')}</Text>
        <Pills
          items={[
            { value: 'phone', label: tr('Phone', '手机') },
            { value: 'desktop', label: tr('Desktop', '桌面') }
          ]}
          value={width}
          onPick={(next) => {
            closeSheet()
            setWidth(next)
            web.current?.injectJavaScript(widen(next, screen))
          }}
        />
      </>
    )

  const address = now?.url ? name(now.url) : nameOfPage(page)
  let cover: ReactNode
  if (state.at === 'failed') {
    cover = <Trouble text={sentence(state.why)} detail={nameOfPage(page)} onRetry={retry} />
  } else if (state.at === 'opening' || (failed !== undefined && (lost || !failed))) {
    cover = (
      <View style={s.cover}>
        <Spinner size={24} />
        {!online && (
          <Text style={s.trouble}>
            {tr('The computer is away. The page opens once it is back.', '电脑没有连上，连上后会自动打开。')}
          </Text>
        )}
      </View>
    )
  } else if (failed) {
    cover = <Trouble text={failed} detail={nameOfPage(page)} onRetry={retry} />
  }
  return (
    <Animated.View style={[s.whole, { paddingTop: insets.top }, lift]}>
      <View
        style={s.whole}
        onLayout={({ nativeEvent: { layout } }) => setSize({ width: layout.width, height: layout.height })}
      >
        {state.at === 'open' && screen > 0 && (
          <GestureDetector gesture={markup.gesture}>
            <View
              ref={view}
              collapsable={false}
              style={s.whole}
              accessibilityElementsHidden={!!cover}
              importantForAccessibility={cover ? 'no-hide-descendants' : 'auto'}
            >
              <WebView<object>
                ref={web}
                source={{ uri: state.url }}
                style={s.web}
                originWhitelist={['*']}
                applicationNameForUserAgent={`Karas/${open!.secret}`}
                onShouldStartLoadWithRequest={mayGo}
                onNavigationStateChange={heard}
                onLoad={({ nativeEvent }) => {
                  if (!showsError.current) {
                    setFailed(undefined)
                    markup.loaded(nativeEvent.url)
                  }
                }}
                onMessage={({ nativeEvent }) => markup.heard(nativeEvent.data)}
                onError={({ nativeEvent }) =>
                  fail(
                    open!.silent
                      ? tr('Nothing is listening there anymore. Is the server still running?', '那里已经没有程序在监听了，服务还在运行吗？')
                      : tr(`The page didn't load (${nativeEvent.description}).`, `页面没有加载出来（${nativeEvent.description}）。`)
                  )
                }
                onHttpError={({ nativeEvent }) => {
                  if ('file' in page && nativeEvent.statusCode === 404) {
                    fail(tr('This file isn’t there anymore.', '这个文件已经不在了。'))
                  }
                }}
                onContentProcessDidTerminate={() => web.current?.reload()}
                onRenderProcessGone={() => fail(tr('The page took too much memory and was closed.', '页面占用内存太多，已被关闭。'))}
                renderError={() => <View />}
                injectedJavaScriptBeforeContentLoaded={width === 'desktop' ? widen(width, screen) : undefined}
                setSupportMultipleWindows={false}
                geolocationEnabled={false}
                mediaCapturePermissionGrantType="deny"
                allowsInlineMediaPlayback
                allowsBackForwardNavigationGestures
              />
            </View>
          </GestureDetector>
        )}
        {marking && <MarkupOver markup={markup} />}
        {cover}
      </View>
      {lost && (
        <View style={s.strip} accessibilityLiveRegion="polite">
          <Text style={s.stripText}>
            {online
              ? tr('The page was cut off from the computer.', '页面和电脑断开了。')
              : tr('The computer is away. The page goes on once it is back.', '电脑没有连上，连上后页面会继续。')}
          </Text>
          {online && (
            <Press style={s.stripAction} onPress={retry}>
              <Text style={s.stripActionText}>{tr('Try again', '重试')}</Text>
            </Press>
          )}
        </View>
      )}
      {open?.asks !== undefined && !lost && !marking && failed === undefined && (
        <View style={s.strip} accessibilityLiveRegion="polite">
          <Text style={s.stripText} numberOfLines={2}>
            {tr(`The page also needs localhost:${open.asks}`, `页面还需要 localhost:${open.asks}`)}
          </Text>
          <Press style={s.stripAction} onPress={() => void allow(open.asks!)}>
            <Text style={s.stripActionText}>{tr('Allow', '允许')}</Text>
          </Press>
          <Press style={s.stripAction} onPress={() => open.answer()} accessibilityLabel={tr('Dismiss', '忽略')}>
            <Icon name="X" size={17} color={theme.textMuted} />
          </Press>
        </View>
      )}
      {leads && (
        <View style={s.strip} accessibilityLiveRegion="polite">
          <Text style={s.stripText} numberOfLines={2}>
            {tr(`The page leads to ${hostOf(leads.url)}`, `页面要前往 ${hostOf(leads.url)}`)}
          </Text>
          <Press style={s.stripAction} onPress={() => void follow()}>
            <Text style={s.stripActionText}>
              {leads.port === undefined ? tr('Open in browser', '用浏览器打开') : tr('Open', '打开')}
            </Text>
          </Press>
          <Press style={s.stripAction} onPress={() => setLeads(undefined)} accessibilityLabel={tr('Dismiss', '忽略')}>
            <Icon name="X" size={17} color={theme.textMuted} />
          </Press>
        </View>
      )}
      {marking ? (
        <MarkupPanel markup={markup} />
      ) : (
        <View style={s.bar}>
          <Tool icon="X" label={tr('Close the page', '关闭页面')} onPress={() => nav.goBack()} />
          <Tool icon="ChevronLeft" label={tr('Back', '后退')} onPress={back} disabled={!now?.canGoBack} />
          <Press
            style={s.address}
            onPress={() => session && openPages(computer, session, address)}
            accessibilityLabel={tr(`Address: ${address}`, `地址：${address}`)}
          >
            <Text style={s.addressText} numberOfLines={1} ellipsizeMode="middle">
              {address}
            </Text>
          </Press>
          {now?.loading && state.at === 'open' && failed === undefined ? (
            <Tool icon="Square" label={tr('Stop', '停止加载')} onPress={() => web.current?.stopLoading()} />
          ) : (
            <Tool icon="RefreshCw" label={tr('Reload', '重新加载')} onPress={retry} />
          )}
          <Tool icon="Ellipsis" label={tr('More', '更多')} onPress={more} />
          {!!session && (
            <View>
              <Tool
                icon="Pencil"
                label={tr('Mark up the page', '在页面上标注')}
                onPress={() => markup.start(now?.url ?? '')}
                disabled={!now || !!cover}
              />
              {markup.marks.length > 0 && (
                <View style={s.count} pointerEvents="none">
                  <Text style={s.countText}>{markup.marks.length}</Text>
                </View>
              )}
            </View>
          )}
        </View>
      )}
    </Animated.View>
  )
}

/** Where the web view is, as the computer calls it. */
function shortOf(url: string, page: PageLink): string {
  const there = pageIn(url)
  if (!there || !('port' in there)) {
    return url
  }
  // The port of a file's page is only the phone's.
  return 'file' in page ? decodeURI(there.path.slice(1)) : nameOfPage({ ...there, port: there.port })
}

const hostOf = (url: string): string => /^https?:\/\/([^/?#]+)/i.exec(url)?.[1] ?? url.slice(0, 60)

const make = (t: Theme) =>
  StyleSheet.create({
    whole: { flex: 1, backgroundColor: t.backdropBottom },
    // What pages take for granted.
    web: { flex: 1, backgroundColor: '#ffffff' },
    cover: {
      ...StyleSheet.absoluteFill,
      alignItems: 'center',
      justifyContent: 'center',
      gap: 14,
      padding: 32,
      backgroundColor: t.backdropBottom
    },
    trouble: { fontSize: 16, lineHeight: 23, textAlign: 'center', color: t.textPrimary },
    detail: { fontSize: 13, lineHeight: 18, textAlign: 'center', color: t.textMuted },
    strip: {
      flexDirection: 'row',
      alignItems: 'center',
      paddingLeft: 16,
      paddingRight: 6,
      minHeight: 46,
      borderTopWidth: 1,
      borderTopColor: t.separator,
      backgroundColor: t.bgPanel
    },
    stripText: { flex: 1, paddingVertical: 8, fontSize: 14, lineHeight: 19, color: t.textPrimary },
    stripAction: { minHeight: 44, paddingHorizontal: 10, alignItems: 'center', justifyContent: 'center' },
    stripActionText: { fontSize: 14, fontWeight: '500', color: t.actionText },
    bar: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 2,
      paddingTop: 6,
      paddingHorizontal: 8,
      borderTopWidth: 1,
      borderTopColor: t.separator,
      backgroundColor: t.backdropBottom
    },
    tool: { width: 42, height: 44, borderRadius: 21, alignItems: 'center', justifyContent: 'center' },
    count: {
      position: 'absolute',
      top: 4,
      right: 2,
      minWidth: 16,
      height: 16,
      paddingHorizontal: 4,
      borderRadius: 8,
      alignItems: 'center',
      justifyContent: 'center',
      backgroundColor: t.actionFill
    },
    countText: { fontSize: 10.5, lineHeight: 14, fontWeight: '600', color: t.onActionFill },
    address: {
      flex: 1,
      height: 40,
      marginHorizontal: 4,
      paddingHorizontal: 14,
      borderRadius: 20,
      alignItems: 'center',
      justifyContent: 'center',
      backgroundColor: t.composerControl
    },
    addressText: { fontSize: 14, lineHeight: 19, color: t.textPrimary },
    head: { marginTop: 16, marginBottom: 8, marginHorizontal: 8, fontSize: 13, fontWeight: '500', color: t.textSecondary }
  })
