import { useId } from 'react'
import { StyleSheet, View } from 'react-native'
import Svg, { Defs, LinearGradient, RadialGradient, Rect, Stop } from 'react-native-svg'
import { useMobileColors, useMobileColorScheme } from '../theme/use-mobile-color-scheme'

export function HomeBackdrop({ chatVisible }: { chatVisible: boolean }) {
  const colors = useMobileColors()
  const scheme = useMobileColorScheme()
  const id = useId().replace(/[^a-zA-Z0-9_-]/g, '')
  // The embedded chat document paints its own base right up to the native header.
  if (chatVisible) {
    return (
      <View
        pointerEvents="none"
        style={[StyleSheet.absoluteFill, { backgroundColor: colors.bgBase }]}
      />
    )
  }
  return (
    <Svg pointerEvents="none" style={StyleSheet.absoluteFill} width="100%" height="100%">
      <Defs>
        <LinearGradient id={`homeBg${id}`} x1="0%" y1="0%" x2="0%" y2="100%">
          <Stop offset="0" stopColor={colors.backdropTop} />
          <Stop offset="1" stopColor={colors.backdropBottom} />
        </LinearGradient>
        <RadialGradient id={`homeGlow${id}`} cx="25%" cy="0%" rx="100%" ry="100%">
          <Stop
            offset="0"
            stopColor={colors.backdropGlow}
            stopOpacity={scheme === 'dark' ? 0.18 : 0.32}
          />
          <Stop offset="0.5" stopColor={colors.backdropGlow} stopOpacity={0.06} />
          <Stop offset="1" stopColor={colors.backdropGlow} stopOpacity={0} />
        </RadialGradient>
      </Defs>
      <Rect x={0} y={0} width="100%" height="100%" fill={`url(#homeBg${id})`} />
      <Rect x={0} y={0} width="100%" height="100%" fill={`url(#homeGlow${id})`} />
    </Svg>
  )
}
