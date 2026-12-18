import { memo, useId } from 'react'
import { StyleSheet, View } from 'react-native'
import Svg, { Defs, LinearGradient, RadialGradient, Rect, Stop } from 'react-native-svg'
import { useMobileColorScheme, useMobileColors } from '../../theme/use-mobile-color-scheme'

/** Glacial Slate vertical gradient + restrained cool glow behind the chat transcript. */
export const MobileNativeChatBackdrop = memo(
  function MobileNativeChatBackdrop(): React.JSX.Element {
    const colors = useMobileColors()
    const scheme = useMobileColorScheme()
    const idBase = useId().replace(/[^a-zA-Z0-9_-]/g, '')
    const bgId = `chatBg_${idBase}`
    const glowId = `chatGlow_${idBase}`

    return (
      <View pointerEvents="none" style={StyleSheet.absoluteFill}>
        <Svg style={StyleSheet.absoluteFill} width="100%" height="100%">
          <Defs>
            <LinearGradient id={bgId} x1="0" y1="0" x2="0" y2="1">
              <Stop offset="0" stopColor={colors.backdropTop} stopOpacity={1} />
              <Stop offset="1" stopColor={colors.backdropBottom} stopOpacity={1} />
            </LinearGradient>
            <RadialGradient id={glowId} cx="28%" cy="16%" r="58%">
              <Stop
                offset="0"
                stopColor={colors.backdropGlow}
                stopOpacity={scheme === 'dark' ? 0.12 : 0.22}
              />
              <Stop offset="1" stopColor={colors.backdropTop} stopOpacity={0} />
            </RadialGradient>
          </Defs>
          <Rect x={0} y={0} width="100%" height="100%" fill={`url(#${bgId})`} />
          <Rect x={0} y={0} width="100%" height="100%" fill={`url(#${glowId})`} />
        </Svg>
      </View>
    )
  }
)
