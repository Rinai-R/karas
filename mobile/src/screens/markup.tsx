import { randomUUID } from 'expo-crypto'
import * as Haptics from 'expo-haptics'
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type RefObject
} from 'react'
import { AccessibilityInfo, Image, Keyboard, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native'
import { Gesture, type LegacyManualGesture } from 'react-native-gesture-handler'
import Swipeable from 'react-native-gesture-handler/ReanimatedSwipeable'
import Animated, { useAnimatedProps, useSharedValue, type SharedValue } from 'react-native-reanimated'
import Svg, { Circle, G, Path, Rect, Text as Letters } from 'react-native-svg'
import { captureRef } from 'react-native-view-shot'
import type { WebView } from 'react-native-webview'
import { scheduleOnRN } from 'react-native-worklets'
import type { Computer } from '../desk/computer'
import {
  boundsOf,
  carried,
  keyOfMarks,
  marksOf,
  messageOf,
  nameOfFound,
  onMarks,
  pathOf,
  readPage,
  setMarks,
  shotsOf,
  thinned,
  usedShots,
  withoutAnchor,
  type Found,
  type Mark,
  type Place,
  type Point,
  type Shot
} from '../desk/markup'
import { markup } from '../desk/markup-page'
import { filesLeaving, sendMessage } from '../desk/outbox'
import { keepShot, trimShots } from '../disk'
import { tr } from '../i18n'
import { useStyles, useTheme, type Theme } from '../theme'
import { Press } from '../ui/basics'
import { Icon } from '../ui/icon'
import { Appear } from '../ui/motion'
import { toast } from '../ui/sheet'

/** The same on every page and in the picture, whatever the theme. */
const PICKED = '#3E7BFA'
const DRAWN = '#E5484D'
/** A finger that moves less than this tapped, and a quick one may slip more. No word is as short. */
const SLIP = 18
const QUICK = { ms: 200, slip: 28 }
const ANSWER_WITHIN = 2000
/** How many of its lines the list shows before it scrolls. */
const LINES = 3
const LINE = 54

type Size = { width: number; height: number }
type Places = Record<string, Place | null>

const within = ({ x, y, width, height }: Place, size: Size): boolean =>
  Math.min(x + width, size.width) - Math.max(x, 0) > Math.min(width, 24) / 2 &&
  Math.min(y + height, size.height) - Math.max(y, 0) > Math.min(height, 24) / 2

/** The marks, each where its thing is. */
function Marks({ marks, places, size }: { marks: Mark[]; places: Places; size: Size }) {
  return (
    <Svg width={size.width} height={size.height} style={StyleSheet.absoluteFill}>
      {marks.map(({ id, on, stroke }, at) => {
        const place = places[id]
        if (!place) {
          return null
        }
        const drawn = stroke && carried(stroke, on.place, place)
        const from = drawn?.[0] ?? place
        // Within the page if it only sticks out a little, and gone if what it is at is.
        const near = (at: number, most: number): number =>
          at < -13 || at > most + 13 ? at : Math.min(most - 13, Math.max(13, at))
        const badge = { x: near(from.x, size.width), y: near(from.y, size.height) }
        return (
          <G key={id}>
            {drawn ? (
              <>
                <Path d={pathOf(drawn)} stroke="#ffffff" strokeOpacity={0.75} strokeWidth={7} fill="none" strokeLinecap="round" strokeLinejoin="round" />
                <Path d={pathOf(drawn)} stroke={DRAWN} strokeWidth={4} fill="none" strokeLinecap="round" strokeLinejoin="round" />
              </>
            ) : (
              <Rect
                x={place.x - 2}
                y={place.y - 2}
                width={place.width + 4}
                height={place.height + 4}
                rx={6}
                fill={PICKED}
                fillOpacity={0.1}
                stroke={PICKED}
                strokeWidth={2.5}
              />
            )}
            <Circle cx={badge.x} cy={badge.y} r={12} fill={drawn ? DRAWN : PICKED} stroke="#ffffff" strokeWidth={1.5} />
            <Letters x={badge.x} y={badge.y + 4.5} fontSize={13} fontWeight="bold" fill="#ffffff" textAnchor="middle">
              {at + 1}
            </Letters>
          </G>
        )
      })}
    </Svg>
  )
}

const MovingPath = Animated.createAnimatedComponent(Path)

/** What the finger draws right now. */
function Stroke({ points, size }: { points: SharedValue<Point[]>; size: Size }) {
  const props = useAnimatedProps(() => ({ d: points.value.length > 1 ? pathOf(points.value) : '' }))
  return (
    <Svg width={size.width} height={size.height} style={StyleSheet.absoluteFill}>
      <MovingPath animatedProps={props} stroke={DRAWN} strokeWidth={4} fill="none" strokeLinecap="round" strokeLinejoin="round" />
    </Svg>
  )
}

/** A picture and its marks, out of sight, until it was taken. */
function Print({ shot, marks, done }: Printing) {
  const view = useRef<ComponentRef<typeof View>>(null)
  const take = (): void => {
    // Drawn only in the frame after it is there.
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        captureRef(view, { format: 'jpg', quality: 0.9 }).then(done, () => done(undefined))
      })
    )
  }
  const mine = marks.map((mark) => (mark.shot?.uri === shot.uri ? mark : undefined))
  return (
    <View ref={view} collapsable={false} style={[styles.away, { width: shot.width, height: shot.height }]} pointerEvents="none">
      <Image source={{ uri: shot.uri }} style={StyleSheet.absoluteFill} onLoad={take} onError={() => done(undefined)} fadeDuration={0} />
      <Marks
        marks={marks}
        places={Object.fromEntries(mine.flatMap((mark) => (mark ? [[mark.id, mark.at]] : [])))}
        size={shot}
      />
    </View>
  )
}

type Web = RefObject<WebView<object> | null>

type Printing = { shot: Shot; marks: Mark[]; done: (uri: string | undefined) => void }

export type Markup = {
  marks: Mark[]
  /** Whether the page is being marked up. */
  on: boolean
  /** The address of the page, as the marks on it have it. */
  here: string
  places: Places
  size: Size
  /** The mark whose note is written. */
  editing: string | undefined
  /** What the finger draws right now. */
  points: SharedValue<Point[]>
  gesture: LegacyManualGesture
  /** The picture that is made to be sent. */
  print: Printing | undefined
  sending: boolean
  canUndo: boolean
  start: (url: string) => void
  stop: () => void
  /** The page is another one now, or was loaded anew. */
  loaded: (url: string) => void
  /** The address is this one now, which some pages change without loading. */
  moved: (url: string) => void
  /** Takes what the page says. */
  heard: (text: string) => void
  send: () => Promise<void>
  edit: (id: string | undefined) => void
  undo: () => void
  drop: (id: string) => void
  write: (id: string, note: string) => void
}

/** Marks on the page that is open, for the session it came from. */
export function useMarkup({ computer, session, web, view, size, name: nameOf }: {
  computer: Computer
  session: string
  web: Web
  /** What of the screen is the page. */
  view: RefObject<ComponentRef<typeof View> | null>
  size: Size
  /** What the computer calls an address of the web view. */
  name: (url: string) => string
}): Markup {
  const key = keyOfMarks(computer.id, session)
  const name = useCallback((url: string) => nameOf(withoutAnchor(url)), [nameOf])
  const marks = useSyncExternalStore(onMarks, () => marksOf(key))
  const [on, setOn] = useState(false)
  const [places, setPlaces] = useState<Places>({})
  const [here, setHere] = useState('')
  const [editing, setEditing] = useState<string>()
  const [print, setPrint] = useState<Printing>()
  const [sending, setSending] = useState(false)
  const past = useRef<Mark[][]>([])
  /** What was set here last. Marks of a message that came back can't be undone away. */
  const last = useRef<Mark[]>(undefined)
  const asks = useRef(new Map<number, (found: Found | null) => void>())
  const count = useRef(0)
  /** A mark or the message is being made. Only one at a time: the next mark would be in the picture of
   * a page that moved, and the message is of the marks as they were when it was begun. */
  const making = useRef<'mark' | 'message'>(undefined)
  /** What is true now, for what is done after something was waited for. */
  const now = useRef({ places, size, editing })
  now.current = { places, size, editing }

  const run = useCallback((script: string) => web.current?.injectJavaScript(script), [web])

  const change = useCallback(
    (next: Mark[]): void => {
      const before = marksOf(key)
      past.current = before === last.current ? [...past.current, before] : [before]
      last.current = next
      setMarks(key, next)
    },
    [key]
  )

  // The page tells where they are for as long as it is marked up.
  const mine = marks.filter(({ on: { url } }) => url === here)
  const watched = JSON.stringify(mine.map(({ id, on: { selector } }) => ({ id, selector })))
  useEffect(() => {
    if (on) {
      run(markup.watch(JSON.parse(watched)))
    }
  }, [on, run, watched, here])

  const start = (url: string): void => {
    // The pictures of what could be undone go as well.
    past.current = []
    // One that is being made isn't known to anyone yet.
    if (!making.current) {
      trimShots(new Set([...usedShots(), ...filesLeaving()]))
    }
    setHere(name(url))
    setOn(true)
    run(markup.start)
  }

  const stop = useCallback((): void => {
    Keyboard.dismiss()
    setEditing(undefined)
    setOn(false)
    setPlaces({})
    run(markup.stop)
  }, [run])

  const loaded = (url: string): void => {
    if (on) {
      setHere(name(url))
      setPlaces({})
      run(markup.start)
      run(markup.watch(JSON.parse(watched)))
    }
  }

  const moved = (url: string): void => {
    if (on && name(url) !== here) {
      setHere(name(url))
      setPlaces({})
    }
  }

  const add = useCallback(
    async (at: Point, stroke?: Point[]): Promise<void> => {
      if (making.current) {
        return
      }
      making.current = 'mark'
      try {
        const id = randomUUID()
        const ask = ++count.current
        const asked = new Promise<Found | null>((resolve) => {
          asks.current.set(ask, resolve)
          setTimeout(() => resolve(null), ANSWER_WITHIN)
        })
        run(stroke ? markup.over(ask, id, boundsOf(stroke)) : markup.at(ask, id, at.x, at.y))
        const { size, places } = now.current
        const [found, uri] = await Promise.all([
          asked,
          captureRef(view, { format: 'jpg', quality: 0.92 })
            .then((from) => keepShot(from, id))
            .catch(() => undefined)
        ])
        asks.current.delete(ask)
        if (!found || !uri) {
          toast(
            found
              ? tr('No picture could be taken. Try again.', '没能截下页面，请再试一次。')
              : tr('The page did not answer. Try again.', '页面没有反应，请再试一次。')
          )
          return
        }
        void Haptics.selectionAsync()
        const shot = { uri, ...size }
        const mark: Mark = { id, on: { ...found, url: name(found.url) }, stroke, note: '', shot, at: found.place }
        // All that can be seen in one picture is in one.
        const others = marksOf(key).map((other) => {
          const place = other.on.url === mark.on.url ? places[other.id] : undefined
          return place && within(place, size) ? { ...other, shot, at: place } : other
        })
        change([...others, mark])
        setHere(mark.on.url)
        setPlaces((had) => ({ ...had, [id]: found.place }))
        setEditing(id)
      } finally {
        making.current = undefined
      }
    },
    [change, key, name, run, view]
  )

  const points = useSharedValue<Point[]>([])
  const follows = useSharedValue(false)
  const since = useSharedValue(0)
  const touched = useRef(0)
  const lifted = useCallback(
    (all: Point[], ms: number): void => {
      touched.current = Date.now()
      const clear = (): void => {
        points.value = []
      }
      const first = all[0]
      if (!first) {
        return clear()
      }
      // While a note is written, the first tap only ends that.
      if (now.current.editing !== undefined) {
        Keyboard.dismiss()
        setEditing(undefined)
        return clear()
      }
      const { width, height } = boundsOf(all)
      const slip = Math.hypot(width, height)
      const isTap = slip < SLIP || (ms < QUICK.ms && slip < QUICK.slip)
      if (isTap) {
        clear()
      }
      void add(first, isTap ? undefined : thinned(all)).finally(clear)
    },
    [add, points]
  )
  const gesture = useMemo(
    () =>
      // It only watches: the page still gets two fingers, and scrolls and zooms by them.
      Gesture.Manual()
        .enabled(on && !sending)
        .onTouchesDown((event) => {
          const touch = event.allTouches[0]
          if (event.numberOfTouches > 1 || !touch) {
            follows.value = false
            points.value = []
            return
          }
          follows.value = true
          since.value = Date.now()
          points.value = [{ x: touch.x, y: touch.y }]
        })
        .onTouchesMove((event) => {
          const touch = event.allTouches[0]
          if (follows.value && touch) {
            points.value = [...points.value, { x: touch.x, y: touch.y }]
          }
        })
        .onTouchesUp((event, manager) => {
          if (event.numberOfTouches > 0) {
            return
          }
          if (follows.value) {
            follows.value = false
            scheduleOnRN(lifted, points.value, Date.now() - since.value)
          }
          manager.fail()
        })
        .onTouchesCancelled((_, manager) => {
          follows.value = false
          points.value = []
          manager.fail()
        }),
    [on, sending, follows, points, since, lifted]
  )

  const reader = useRef(false)
  useEffect(() => {
    void AccessibilityInfo.isScreenReaderEnabled().then((enabled) => (reader.current = enabled))
    const changed = AccessibilityInfo.addEventListener('screenReaderChanged', (enabled) => (reader.current = enabled))
    return () => changed.remove()
  }, [])

  const heard = (text: string): void => {
    const said = on ? readPage(text) : undefined
    if (!said) {
      return
    }
    if ('found' in said) {
      asks.current.get(said.ask)?.(said.found)
    } else if ('places' in said) {
      setPlaces(said.places)
    } else if (reader.current && Date.now() - touched.current > 800) {
      // A screen reader taps without a finger.
      void add(said.clicked)
    }
  }

  // The keyboard takes half of the page, and what the note is about should stay in what is left.
  useEffect(() => {
    if (editing !== undefined) {
      // The web view gets its new size a little later.
      const timer = setTimeout(() => run(markup.show(editing)), 150)
      return () => clearTimeout(timer)
    }
  }, [editing, run, size.height])
  useEffect(() => {
    if (editing !== undefined) {
      const hidden = Keyboard.addListener('keyboardDidHide', () => setEditing(undefined))
      return () => hidden.remove()
    }
  }, [editing])

  const send = async (): Promise<void> => {
    const all = marksOf(key)
    if (!all.length || making.current) {
      return
    }
    making.current = 'message'
    setSending(true)
    points.value = []
    try {
      const files: { name: string; uri: string }[] = []
      for (const shot of shotsOf(all)) {
        const made = await new Promise<string | undefined>((done) => setPrint({ shot, marks: all, done }))
        const uri = made && (await keepShot(made, `sent-${randomUUID()}`).catch(() => undefined))
        if (!uri) {
          // The notes speak of it.
          toast(tr('A picture could not be made. Your marks are still here.', '有一张图没能生成，标注都还在。'))
          return
        }
        files.push({ name: `page-${files.length + 1}.jpg`, uri })
      }
      sendMessage(computer, session, messageOf(all), files, { key, marks: all })
      past.current = []
      stop()
      toast(
        computer.reach === 'online'
          ? tr('Sent', '已发送')
          : tr('It goes once the computer is back.', '电脑连上后会自动发出。')
      )
    } finally {
      making.current = undefined
      setPrint(undefined)
      setSending(false)
    }
  }

  /** Not while the message is made. */
  const unlessSent =
    <A extends unknown[]>(change: (...args: A) => void) =>
    (...args: A): void => {
      if (making.current !== 'message') {
        change(...args)
      }
    }

  return {
    marks,
    on,
    here,
    places,
    size,
    editing,
    points,
    gesture,
    print,
    sending,
    start,
    stop: unlessSent(stop),
    loaded,
    moved,
    heard,
    send,
    edit: unlessSent(setEditing),
    canUndo: past.current.length > 0 && marks === last.current,
    undo: unlessSent(() => {
      const before = past.current.pop()
      if (before) {
        setEditing(undefined)
        last.current = before
        setMarks(key, before)
      }
    }),
    drop: unlessSent((id: string) => {
      setEditing(undefined)
      change(marksOf(key).filter((mark) => mark.id !== id))
    }),
    // Never dropped: a note that comes too late for the message stays on the page.
    write: (id: string, note: string) => {
      const all = marksOf(key)
      if (all.some((mark) => mark.id === id && mark.note !== note)) {
        change(all.map((mark) => (mark.id === id ? { ...mark, note } : mark)))
      }
    }
  }
}

/** What lies over the page while it is marked up. */
export function MarkupOver({ markup: { marks, places, points, size, print } }: { markup: Markup }) {
  return (
    <>
      <View style={StyleSheet.absoluteFill} pointerEvents="none" accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
        <Marks marks={marks} places={places} size={size} />
        <Stroke points={points} size={size} />
      </View>
      {print && <Print key={print.shot.uri} {...print} />}
    </>
  )
}

function Line({ mark, number, markup, last }: { mark: Mark; number: number; markup: Markup; last: boolean }) {
  const s = useStyles(make)
  const theme = useTheme()
  const { id, on, stroke, note } = mark
  const isEdited = markup.editing === id
  const [text, setText] = useState(note)
  const written = useRef(text)
  written.current = text
  const { write } = markup
  const keep = useRef(write)
  keep.current = write
  useEffect(() => {
    if (!isEdited) {
      setText(note)
      return
    }
    return () => keep.current(id, written.current.trim())
    // Only once it isn't written anymore.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isEdited])
  const what = `${stroke ? tr('Drawn over ', '画在 ') : ''}${nameOfFound(on)}${on.url === markup.here ? '' : ` · ${on.url}`}`
  const badge = (
    <View style={[s.badge, { backgroundColor: stroke ? DRAWN : PICKED }]}>
      <Text style={s.number}>{number}</Text>
    </View>
  )
  if (isEdited) {
    return (
      <View style={s.line}>
        {badge}
        <View style={s.grow}>
          <TextInput
            style={s.input}
            value={text}
            onChangeText={setText}
            placeholder={tr('What should change here?', '这里要怎么改？')}
            placeholderTextColor={theme.textMuted}
            autoFocus
            multiline
            submitBehavior="blurAndSubmit"
            returnKeyType="done"
            maxLength={2000}
          />
          <Text style={s.what} numberOfLines={1}>
            {what}
          </Text>
        </View>
        <Press style={s.tool} onPress={() => markup.edit(undefined)} accessibilityLabel={tr('Done', '完成')}>
          <Icon name="Check" size={20} color={theme.actionText} />
        </Press>
      </View>
    )
  }
  return (
    <Swipeable
      renderRightActions={() => (
        <View style={s.gone}>
          <Icon name="Trash2" size={18} color="#ffffff" />
        </View>
      )}
      rightThreshold={64}
      overshootRight={false}
      onSwipeableWillOpen={() => markup.drop(id)}
    >
      <Press
        style={[s.line, s.ground, !last && s.under]}
        onPress={() => markup.edit(id)}
        accessibilityLabel={`${number}. ${note || tr('No note', '没有说明')}. ${what}`}
        accessibilityHint={tr('Changes the note', '修改说明')}
        accessibilityActions={[{ name: 'delete', label: tr('Remove the mark', '移除这个标注') }]}
        onAccessibilityAction={() => markup.drop(id)}
      >
        {badge}
        <View style={s.grow}>
          <Text style={[s.note, !note && s.empty]} numberOfLines={1}>
            {note || tr('Add a note', '添加说明')}
          </Text>
          <Text style={s.what} numberOfLines={1}>
            {what}
          </Text>
        </View>
      </Press>
    </Swipeable>
  )
}

/** All that is sent, and what to do with it. It is where the bar of the page is otherwise. */
export function MarkupPanel({ markup }: { markup: Markup }) {
  const s = useStyles(make)
  const theme = useTheme()
  const { marks, editing, sending } = markup
  const list = useRef<ComponentRef<typeof ScrollView>>(null)
  const tops = useRef(new Map<string, number>())
  /** The line that was written alone, to come back to among all. */
  const written = useRef<string>(undefined)
  useEffect(() => {
    if (editing !== undefined) {
      written.current = editing
      return
    }
    const id = written.current
    written.current = undefined
    if (id !== undefined) {
      // The others are laid out again by then.
      const timer = setTimeout(() => {
        const top = tops.current.get(id)
        if (top !== undefined) {
          list.current?.scrollTo({ y: Math.max(0, top - LINE), animated: false })
        }
      }, 80)
      return () => clearTimeout(timer)
    }
  }, [editing])
  const shown = marks.map((mark, at) => ({ mark, number: at + 1 })).filter(({ mark }) => editing === undefined || mark.id === editing)
  return (
    <Appear from="below" style={s.panel}>
      {shown.length > 0 && (
        <ScrollView
          ref={list}
          style={{ maxHeight: LINES * LINE + LINE / 3 }}
          keyboardShouldPersistTaps="handled"
        >
          {shown.map(({ mark, number }, at) => (
            <View key={mark.id} onLayout={({ nativeEvent }) => tops.current.set(mark.id, nativeEvent.layout.y)}>
              <Line mark={mark} number={number} markup={markup} last={at === shown.length - 1} />
            </View>
          ))}
        </ScrollView>
      )}
      {editing === undefined && (
        <View style={s.foot}>
          <Press style={s.tool} onPress={markup.stop} disabled={sending} accessibilityLabel={tr('Stop marking', '结束标注')}>
            <Icon name="X" size={21} />
          </Press>
          <Press style={s.tool} onPress={markup.undo} disabled={!markup.canUndo || sending} accessibilityLabel={tr('Undo', '撤销')}>
            <Icon name="Undo2" size={21} />
          </Press>
          <Text style={s.hint} numberOfLines={2}>
            {tr('Tap a thing or draw. Two fingers scroll.', '点选或直接画，双指滚动。')}
          </Text>
          <Press
            style={s.send}
            onPress={() => void markup.send()}
            disabled={!marks.length || sending}
            accessibilityLabel={tr(`Send ${marks.length} to the session`, `把 ${marks.length} 处标注发给会话`)}
          >
            <Icon name="ArrowUp" size={20} color={theme.onActionFill} weight={2} />
          </Press>
        </View>
      )}
    </Appear>
  )
}

const styles = StyleSheet.create({
  // Within the screen it would be seen, and see-through it would be taken so.
  away: { position: 'absolute', left: -10_000, top: 0, overflow: 'hidden', backgroundColor: '#ffffff' }
})

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    panel: { borderTopWidth: 1, borderTopColor: t.separator, backgroundColor: t.bgPanel },
    line: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: LINE, paddingLeft: 16, paddingRight: 8, paddingVertical: 6 },
    ground: { backgroundColor: t.bgPanel },
    under: { borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: t.separator },
    badge: { width: 24, height: 24, borderRadius: 12, alignItems: 'center', justifyContent: 'center' },
    number: { fontSize: 13, lineHeight: 17, fontWeight: '600', color: '#ffffff' },
    note: { fontSize: 15, lineHeight: 20, color: t.textPrimary },
    empty: { color: t.textSecondary },
    what: { marginTop: 1, fontSize: 12.5, lineHeight: 17, color: t.textMuted },
    input: { maxHeight: 88, padding: 0, fontSize: 16, lineHeight: 21, color: t.textPrimary },
    gone: { flex: 1, alignItems: 'flex-end', justifyContent: 'center', paddingRight: 22, backgroundColor: '#c62a2f' },
    foot: { flexDirection: 'row', alignItems: 'center', gap: 2, paddingTop: 6, paddingHorizontal: 8 },
    tool: { width: 44, height: 44, borderRadius: 22, alignItems: 'center', justifyContent: 'center' },
    hint: { flex: 1, paddingHorizontal: 6, fontSize: 13.5, lineHeight: 18, color: t.textSecondary },
    send: { width: 44, height: 44, borderRadius: 22, alignItems: 'center', justifyContent: 'center', backgroundColor: t.actionFill }
  })
