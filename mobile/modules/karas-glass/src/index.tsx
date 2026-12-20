import { requireNativeView, requireOptionalNativeModule } from 'expo'
import {
  useEffect,
  useState,
  type ComponentType,
  type ReactNode,
  type Ref,
  type RefObject
} from 'react'
import {
  Platform,
  View,
  findNodeHandle,
  type HostInstance,
  type NativeSyntheticEvent,
  type StyleProp,
  type ViewProps,
  type ViewStyle
} from 'react-native'

/**
 * How the Android glass draws: `liquid` (Android 13+: blur, refraction, saturation and a rim light),
 * `blur` (Android 12: blur and saturation), `none` (no blur: the surface's opaque tint carries it).
 */
export type GlassLevel = 'none' | 'blur' | 'liquid'

/** The look of one piece of glass, in dp where it is a length. */
export type GlassLook = {
  /** Blur of what is under it. */
  blur: number
  /** How far in from the rim the edge bends what is under it, and by how much at most. */
  refraction: number
  refractionAmount: number
  /** Magnification of the middle; 1: none. */
  magnify: number
  /** Colour saturation of what shows through; 1: unchanged. */
  saturation: number
  /** The rim light (`#rrggbbaa`) and its width. */
  rimColor: string
  rimWidth: number
}

type NativeGlassProps = Omit<GlassLook, 'blur'> & {
  targetId?: number | null
  radius: number
  cornerRadius: number
  fill: string
  onGlassState: (event: NativeSyntheticEvent<{ level: GlassLevel }>) => void
  style?: StyleProp<ViewStyle>
  pointerEvents?: ViewProps['pointerEvents']
}

/** The module exists only in an Android build that has it; anywhere else this glass draws nothing. */
const available = Platform.OS === 'android' && requireOptionalNativeModule('KarasGlass') !== null
type TargetProps = ViewProps & { ref?: Ref<HostInstance> }

const NativeTarget = available
  ? requireNativeView<TargetProps>('KarasGlass', 'KarasGlassTargetView')
  : null
const NativeGlass: ComponentType<NativeGlassProps> | null = available
  ? requireNativeView<NativeGlassProps>('KarasGlass', 'KarasGlassView')
  : null

/** What Android glass blurs: put the scrolling content in it, and the glass beside it, never inside. */
export function GlassTarget(props: TargetProps) {
  return NativeTarget === null ? <View {...props} /> : <NativeTarget {...props} />
}

/**
 * The Android glass copy of `target` behind a surface with `cornerRadius` (dp). `fill` is the page
 * colour under the content. `onLevel` says how it draws, so the surface adds the tint and rim the
 * native side does not.
 */
export function GlassBackdrop({
  target,
  look,
  cornerRadius,
  fill,
  onLevel,
  style
}: {
  target: RefObject<HostInstance | null>
  look: GlassLook
  cornerRadius: number
  fill: string
  onLevel: (level: GlassLevel) => void
  style?: StyleProp<ViewStyle>
}): ReactNode {
  const [targetId, setTargetId] = useState<number | null>(null)
  useEffect(() => {
    if (NativeGlass === null) {
      onLevel('none')
      return
    }
    setTargetId(target.current === null ? null : (findNodeHandle(target.current) ?? null))
  }, [onLevel, target])
  if (NativeGlass === null) {
    return null
  }
  const { blur, ...rest } = look
  return (
    <NativeGlass
      {...rest}
      targetId={targetId}
      radius={blur}
      cornerRadius={cornerRadius}
      fill={fill}
      onGlassState={(event) => onLevel(event.nativeEvent.level)}
      style={style}
      pointerEvents="none"
    />
  )
}
