import { StyleSheet } from 'react-native'
import Svg, { Defs, LinearGradient, RadialGradient, Rect, Stop } from 'react-native-svg'
import { useMobileColors, useMobileColorScheme } from '../theme/use-mobile-color-scheme'

export function HomeBackdrop({ chatVisible }: { chatVisible: boolean }) {
  const colors = useMobileColors()
  const scheme = useMobileColorScheme()
  return (
    <Svg pointerEvents="none" style={StyleSheet.absoluteFill} width="100%" height="100%">
      <Defs>
        <LinearGradient id="homeBg" x1="0" y1="0" x2="0" y2="1">
          <Stop offset="0" stopColor={colors.backdropTop} stopOpacity={1} />
          <Stop
            offset={chatVisible ? '0.11' : '1'}
            stopColor={chatVisible ? colors.bgBase : colors.backdropBottom}
            stopOpacity={1}
          />
        </LinearGradient>
        <RadialGradient id="homeGlow" cx="25%" cy="0%" rx="90%" ry={chatVisible ? '11%' : '42%'}>
          <Stop
            offset="0"
            stopColor={colors.backdropGlow}
            stopOpacity={scheme === 'dark' ? 0.24 : 0.48}
          />
          <Stop offset="1" stopColor={colors.backdropTop} stopOpacity={0} />
        </RadialGradient>
      </Defs>
      <Rect x={0} y={0} width="100%" height="100%" fill="url(#homeBg)" />
      <Rect x={0} y={0} width="100%" height="100%" fill="url(#homeGlow)" />
    </Svg>
  )
}
