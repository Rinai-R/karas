import { useCallback, useEffect, useState, useSyncExternalStore } from 'react'
import {
  BackHandler,
  Image,
  Keyboard,
  StyleSheet,
  Text,
  View,
  useWindowDimensions,
  type StyleProp,
  type ViewStyle
} from 'react-native'
import { Gesture, GestureDetector } from 'react-native-gesture-handler'
import Animated, { useAnimatedStyle, useSharedValue, withTiming } from 'react-native-reanimated'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { scheduleOnRN } from 'react-native-worklets'
import type { Computer } from '../desk/computer'
import { useComputer } from '../desk/desks'
import { gotPicture, onPictures, wantPicture, wasLost, type Got } from '../desk/pictures'
import type { Picture } from '../desk/types'
import { tr } from '../i18n'
import { useStyles, useTheme, type Theme } from '../theme'
import { Press } from './basics'
import { Icon } from './icon'
import { Appear, EASE, Spinner } from './motion'
import { said } from './sheet'

/** The pictures of an item, and the session they belong to. */
export type Album = { computer: Computer; session: string; pictures: Picture[] }

const TALLEST = 360
const THUMB = 88
/** How large one is taken to be that can't be measured. */
const UNKNOWN = { width: 240, height: 150 }

/** Gets a picture once it is drawn, and again when a lost connection is back. */
export function usePicture({ computer, session }: Album, picture: Picture, full = false): [Got | undefined, () => void] {
  const got = useSyncExternalStore(onPictures, () => gotPicture(computer, picture, full))
  const online = useComputer(computer.id)?.reach === 'online'
  const lost = wasLost(got)
  const { id } = picture
  useEffect(() => {
    // Without a connection it may still be kept here.
    wantPicture(computer, session, picture, full, online && lost)
    // The picture is a new object with all news of its conversation.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [computer, session, id, full, online, lost])
  const retry = useCallback(() => wantPicture(computer, session, picture, full, true), [computer, session, picture, full])
  return [got, retry]
}

const sizeOf = ({ width, height }: Picture): { width: number; height: number } =>
  width && height ? { width, height } : UNKNOWN

/** What a frame holds while there is no picture in it. */
function Without({ got, small }: { got: Got | undefined; small: boolean }) {
  const s = useStyles(make)
  const theme = useTheme()
  if (!got?.trouble) {
    return <Spinner size={small ? 14 : 18} />
  }
  return (
    <>
      <Text style={small ? s.troubleSmall : s.trouble} numberOfLines={small ? 3 : 4}>
        {small ? tr("Can't be shown", '图片无法显示') : said(got.trouble)}
      </Text>
      <View style={s.again}>
        <Icon name="RefreshCw" size={12} color={theme.actionText} />
        <Text style={s.againText}>{tr('Try again', '重试')}</Text>
      </View>
    </>
  )
}

/** How wide an `<img>` wants to be, of what there is. */
function asked(width: string, natural: number): ViewStyle['maxWidth'] {
  const [, digits, unit] = /^(\d+(?:\.\d+)?)(px|%)?$/.exec(width.trim()) ?? []
  const value = Number(digits)
  if (!value) {
    return natural
  }
  return unit === '%' ? `${Math.min(100, value)}%` : value
}

/** A picture within an answer. It takes its room before it is there, so nothing moves then. `label`
 * is for where its name stands elsewhere. */
export function Shown({ album, picture, alt, width, label = alt }: {
  album: Album
  picture: Picture
  alt: string
  width: string
  label?: string
}) {
  const s = useStyles(make)
  const [got, retry] = usePicture(album, picture)
  const size = sizeOf(picture)
  const aspect = size.width / size.height
  const most = Math.min(TALLEST * aspect, size.width)
  // Too small for words. They stand beside it instead.
  const tiny = most < 130 || most / aspect < 76
  const failed = !!got?.trouble
  return (
    <View style={s.shown}>
      <View style={{ width: '100%', maxWidth: asked(width, most) }}>
        <Press
          style={[s.frame, { width: '100%', maxWidth: most, aspectRatio: aspect }]}
          onPress={() => (failed ? retry() : openPicture(album, picture, label))}
          accessibilityRole="imagebutton"
          accessibilityLabel={label || tr('Image', '图片')}
        >
          {got?.uri ? (
            <Image source={{ uri: got.uri }} style={s.whole} resizeMode="contain" />
          ) : failed && tiny ? (
            <Icon name="RefreshCw" size={14} />
          ) : (
            <Without got={got} small={tiny} />
          )}
        </Press>
      </View>
      {(!!alt || (failed && tiny)) && (
        <Text style={s.alt} numberOfLines={2}>
          {[alt, failed && tiny && said(got.trouble)].filter(Boolean).join(' · ')}
        </Text>
      )}
    </View>
  )
}

function Thumb({ album, picture, at }: { album: Album; picture: Picture; at: number }) {
  const s = useStyles(make)
  const [got, retry] = usePicture(album, picture)
  const { width, height } = sizeOf(picture)
  const wide = THUMB * Math.min(2, Math.max(0.7, width / height))
  const name = tr(`Image ${at + 1}`, `图片 ${at + 1}`)
  return (
    <Press
      style={[s.frame, { width: wide, height: THUMB }]}
      onPress={() => (got?.trouble ? retry() : openPicture(album, picture, name))}
      accessibilityRole="imagebutton"
      accessibilityLabel={name}
    >
      {got?.uri ? (
        <Image source={{ uri: got.uri }} style={s.whole} resizeMode={width < wide && height < THUMB ? 'center' : 'cover'} />
      ) : (
        <Without got={got} small />
      )}
    </Press>
  )
}

/** Pictures side by side. */
export function Thumbs({ album, style }: { album: Album; style?: StyleProp<ViewStyle> }) {
  const s = useStyles(make)
  return (
    <View style={[s.thumbs, style]}>
      {album.pictures.map((picture, at) => (
        <Thumb key={at} album={album} picture={picture} at={at} />
      ))}
    </View>
  )
}

type Opened = { album: Album; picture: Picture; title: string }

let show: (opened: Opened | undefined) => void = () => {}

/** Shows a picture over the whole screen. */
export function openPicture(album: Album, picture: Picture, title: string): void {
  Keyboard.dismiss()
  show({ album, picture, title })
}

const close = (): void => show(undefined)

/** Holds the picture that is open over all pages. */
export function Viewer() {
  const [opened, setOpened] = useState<Opened>()
  useEffect(() => {
    show = setOpened
  }, [])
  useEffect(() => {
    if (!opened) {
      return
    }
    const back = BackHandler.addEventListener('hardwareBackPress', () => {
      close()
      return true
    })
    return () => back.remove()
  }, [opened])
  return opened ? <Open key={opened.picture.id} {...opened} /> : null
}

const LARGEST = 6

function Open({ album, picture, title }: Opened) {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  const room = useWindowDimensions()
  const [small] = usePicture(album, picture)
  const [full, retry] = usePicture(album, picture, true)
  const size = sizeOf(picture)
  const fit = Math.min(room.width / size.width, (room.height * 0.8) / size.height)
  const [width, height] = [size.width * fit, size.height * fit]

  const scale = useSharedValue(1)
  const x = useSharedValue(0)
  const y = useSharedValue(0)
  const before = useSharedValue({ scale: 1, x: 0, y: 0 })
  const start = (): void => {
    'worklet'
    before.value = { scale: scale.value, x: x.value, y: y.value }
  }
  const reset = (): void => {
    'worklet'
    const calm = { duration: 200, easing: EASE }
    scale.value = withTiming(1, calm)
    x.value = withTiming(0, calm)
    y.value = withTiming(0, calm)
  }
  const pinch = Gesture.Pinch()
    .onStart(start)
    .onUpdate((event) => {
      scale.value = Math.min(LARGEST, Math.max(0.8, before.value.scale * event.scale))
    })
    .onEnd(() => {
      if (scale.value < 1.05) {
        reset()
      }
    })
  const pan = Gesture.Pan()
    .averageTouches(true)
    .onStart(start)
    .onUpdate((event) => {
      if (scale.value <= 1) {
        y.value = Math.max(0, event.translationY)
        return
      }
      // Its edge stays in reach.
      const [mostX, mostY] = [(width * scale.value) / 2, (height * scale.value) / 2]
      x.value = Math.min(mostX, Math.max(-mostX, before.value.x + event.translationX))
      y.value = Math.min(mostY, Math.max(-mostY, before.value.y + event.translationY))
    })
    .onEnd((event) => {
      if (scale.value > 1) {
        return
      }
      if (y.value > 120 || event.velocityY > 900) {
        scheduleOnRN(close)
      } else {
        reset()
      }
    })
  const twice = Gesture.Tap()
    .numberOfTaps(2)
    .onEnd(() => {
      if (scale.value > 1) {
        reset()
      } else {
        scale.value = withTiming(2.5, { duration: 200, easing: EASE })
      }
    })
  const moved = useAnimatedStyle(() => ({
    transform: [{ translateX: x.value }, { translateY: y.value }, { scale: scale.value }]
  }))

  const uri = full?.uri ?? small?.uri
  const trouble = full?.trouble
  return (
    <Appear style={s.viewer}>
      <GestureDetector gesture={Gesture.Race(twice, Gesture.Simultaneous(pinch, pan))}>
        <View style={s.stage}>
          <Animated.View style={[{ width, height }, moved]}>
            {!!uri && (
              <Image
                source={{ uri }}
                style={s.whole}
                resizeMode="contain"
                accessibilityLabel={title || tr('Image', '图片')}
              />
            )}
          </Animated.View>
        </View>
      </GestureDetector>
      <View style={[s.head, { paddingTop: insets.top + 6 }]}>
        <View style={s.grow}>
          <Text style={s.title} numberOfLines={2}>
            {title || tr('Image', '图片')}
          </Text>
          {!!picture.width && !picture.sketch && (
            <Text style={s.size}>
              {picture.width} × {picture.height}
            </Text>
          )}
        </View>
        <Press style={s.close} onPress={close} accessibilityLabel={tr('Close', '关闭')}>
          <Icon name="X" size={22} color="#ffffff" />
        </Press>
      </View>
      {!full?.uri && (
        <Press style={[s.foot, { bottom: insets.bottom + 20 }]} disabled={!trouble} onPress={retry}>
          {trouble ? (
            <>
              <Icon name="RefreshCw" size={14} color="#ffffff" />
              <Text style={s.footText}>{`${said(trouble)} · ${tr('Try again', '重试')}`}</Text>
            </>
          ) : (
            <>
              <Spinner size={14} />
              <Text style={s.footText}>{tr('Getting the large picture…', '正在取大图…')}</Text>
            </>
          )}
        </Press>
      )}
    </Appear>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    grow: { flex: 1, minWidth: 0 },
    whole: { width: '100%', height: '100%' },
    shown: { marginVertical: 8, gap: 5 },
    frame: {
      alignItems: 'center',
      justifyContent: 'center',
      gap: 4,
      overflow: 'hidden',
      borderRadius: 12,
      borderWidth: StyleSheet.hairlineWidth,
      borderColor: t.floatingCardBorder,
      backgroundColor: t.chatPanel
    },
    alt: { fontSize: 12.5 * t.text, lineHeight: 17 * t.text, color: t.textMuted },
    trouble: { paddingHorizontal: 12, fontSize: 13, lineHeight: 18, textAlign: 'center', color: t.textSecondary },
    troubleSmall: { paddingHorizontal: 6, fontSize: 11, lineHeight: 14, textAlign: 'center', color: t.textSecondary },
    again: { flexDirection: 'row', alignItems: 'center', gap: 4 },
    againText: { fontSize: 12, lineHeight: 16, color: t.actionText },
    thumbs: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
    viewer: { position: 'absolute', left: 0, right: 0, top: 0, bottom: 0, backgroundColor: '#000000f2' },
    stage: { flex: 1, alignItems: 'center', justifyContent: 'center' },
    head: {
      position: 'absolute',
      left: 0,
      right: 0,
      top: 0,
      flexDirection: 'row',
      alignItems: 'flex-start',
      paddingLeft: 18,
      paddingRight: 8,
      paddingBottom: 10,
      backgroundColor: '#00000080'
    },
    title: { marginTop: 5, fontSize: 15, lineHeight: 20, fontWeight: '600', color: '#ffffff' },
    size: { fontSize: 12.5, lineHeight: 17, color: '#ffffffb3', fontVariant: ['tabular-nums'] },
    close: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
    foot: {
      position: 'absolute',
      alignSelf: 'center',
      maxWidth: '86%',
      flexDirection: 'row',
      alignItems: 'center',
      gap: 8,
      paddingHorizontal: 14,
      paddingVertical: 9,
      borderRadius: 20,
      backgroundColor: '#1b2433'
    },
    footText: { flexShrink: 1, fontSize: 13, lineHeight: 18, color: '#ffffff' }
  })
