import { BlurView } from 'expo-blur'
import { GlassView, isLiquidGlassAvailable } from 'expo-glass-effect'
import { useState, type ReactNode, type RefObject } from 'react'
import {
  Platform,
  StyleSheet,
  View,
  type HostInstance,
  type StyleProp,
  type ViewProps,
  type ViewStyle
} from 'react-native'
import { GlassBackdrop, type GlassLevel } from '../../../modules/karas-glass/src'
import { useMobileColorScheme, useMobileColors } from '../../theme/use-mobile-color-scheme'

// Little blur, so what passes under stays recognisable; saturated, and bent only in a band at the rim.
const ANDROID_LOOK = {
  blur: 10,
  refraction: 18,
  refractionAmount: 20,
  magnify: 1,
  saturation: 1.35,
  rimWidth: 0.75
} as const

// Read once: the OS version doesn't change while the app runs.
const systemGlass = Platform.OS === 'ios' && isLiquidGlassAvailable()

/**
 * Chrome floating over a page: the system's Liquid Glass on iOS 26, a blurred material on older iOS,
 * the page's blurred and refracted copy on Android 12+ (`target`, a `GlassTarget` beside it), and an
 * almost opaque tint wherever none of these draws. Children are not clipped, so a badge may stand out.
 */
export function GlassSurface({
  target,
  radius,
  style,
  children,
  ...rest
}: ViewProps & {
  /** The page under the surface; Android's glass copies it. */
  target: RefObject<HostInstance | null>
  radius: number
  style?: StyleProp<ViewStyle>
  children?: ReactNode
}) {
  const colors = useMobileColors()
  const scheme = useMobileColorScheme()
  const [level, setLevel] = useState<GlassLevel>('none')
  const shape = { borderRadius: radius }
  if (systemGlass) {
    return (
      <GlassView glassEffectStyle="regular" colorScheme={scheme} style={[style, shape]} {...rest}>
        {children}
      </GlassView>
    )
  }
  const veil =
    Platform.OS === 'ios' || level === 'blur'
      ? colors.glassVeil
      : level === 'liquid'
        ? colors.glassVeilClear
        : colors.floatingChromeFill
  const shadow = scheme === 'dark' ? styles.shadowDark : styles.shadowLight
  return (
    <View style={[shadow, shape, style]} {...rest}>
      <View pointerEvents="none" style={[StyleSheet.absoluteFill, shape, styles.clip]}>
        {Platform.OS === 'ios' ? (
          <BlurView
            intensity={80}
            tint={scheme === 'dark' ? 'systemChromeMaterialDark' : 'systemChromeMaterialLight'}
            style={StyleSheet.absoluteFill}
          />
        ) : (
          <GlassBackdrop
            target={target}
            look={{ ...ANDROID_LOOK, rimColor: colors.glassRim }}
            cornerRadius={radius}
            fill={colors.groupedPage}
            onLevel={setLevel}
            style={StyleSheet.absoluteFill}
          />
        )}
        <View style={[StyleSheet.absoluteFill, { backgroundColor: veil }]} />
      </View>
      {/* Refracting glass lights its own rim; everywhere else a hairline draws the edge. */}
      {level === 'liquid' ? null : (
        <View
          pointerEvents="none"
          style={[
            StyleSheet.absoluteFill,
            shape,
            styles.edge,
            { borderColor: colors.floatingCardBorder }
          ]}
        />
      )}
      {children}
    </View>
  )
}

const styles = StyleSheet.create({
  clip: { overflow: 'hidden' },
  edge: { borderWidth: StyleSheet.hairlineWidth },
  shadowLight: {
    boxShadow: '0px 10px 28px rgba(11, 21, 45, 0.10), 0px 1px 3px rgba(11, 21, 45, 0.06)'
  },
  shadowDark: {
    boxShadow: '0px 12px 32px rgba(3, 6, 14, 0.48), 0px 1px 3px rgba(3, 6, 14, 0.28)'
  }
})
