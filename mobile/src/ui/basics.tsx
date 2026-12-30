import { useState, type ReactNode } from 'react'
import {
  Pressable,
  StyleSheet,
  Text,
  View,
  type PressableProps,
  type StyleProp,
  type TextStyle,
  type ViewStyle
} from 'react-native'
import Svg, { Defs, LinearGradient, RadialGradient, Rect, Stop } from 'react-native-svg'
import { useStyles, useTheme, type Theme } from '../theme'
import { Icon, type IconName } from './icon'

/** The light behind every page but conversations. */
export function Backdrop() {
  const theme = useTheme()
  const shine = theme.isDark ? 0.18 : 0.32
  return (
    <Svg style={StyleSheet.absoluteFill} preserveAspectRatio="none">
      <Defs>
        <LinearGradient id="ground" x1="0" y1="0" x2="0" y2="1">
          <Stop offset="0" stopColor={theme.backdropTop} />
          <Stop offset="1" stopColor={theme.backdropBottom} />
        </LinearGradient>
        <RadialGradient id="glow" cx="25%" cy="0%" rx="100%" ry="100%" fx="25%" fy="0%">
          <Stop offset="0" stopColor={theme.backdropGlow} stopOpacity={shine} />
          <Stop offset="0.5" stopColor={theme.backdropGlow} stopOpacity={0.06} />
          <Stop offset="1" stopColor={theme.backdropGlow} stopOpacity={0} />
        </RadialGradient>
      </Defs>
      <Rect width="100%" height="100%" fill="url(#ground)" />
      <Rect width="100%" height="100%" fill="url(#glow)" />
    </Svg>
  )
}

/** Fades what scrolls under it into the ground, at the bottom or with `top` at the top. */
export function Fade({ height, color, top }: { height: number; color: string; top?: boolean }) {
  return (
    <View style={[styles.fade, { height }, top && styles.over]} pointerEvents="none">
      <Svg width="100%" height="100%" preserveAspectRatio="none">
        <Defs>
          <LinearGradient id="fade" x1="0" y1="0" x2="0" y2="1">
            <Stop offset="0" stopColor={color} stopOpacity={0} />
            <Stop offset="0.78" stopColor={color} />
          </LinearGradient>
        </Defs>
        <Rect width="100%" height="100%" fill="url(#fade)" />
      </Svg>
    </View>
  )
}

type PressProps = Omit<PressableProps, 'style' | 'children'> & {
  style?: StyleProp<ViewStyle>
  /** Lights up while it is pressed, instead of getting fainter. */
  lights?: boolean
  children?: ReactNode
}

export function Press({ style, lights, children, ...props }: PressProps) {
  const theme = useTheme()
  const [down, setDown] = useState(false)
  return (
    <Pressable
      accessibilityRole="button"
      {...props}
      // One that does nothing doesn't look as if it did.
      onPressIn={() => setDown(!!props.onPress)}
      onPressOut={() => setDown(false)}
      style={[
        style,
        down && (lights ? { backgroundColor: theme.translucentFill } : styles.pressed),
        props.disabled && styles.disabled
      ]}
    >
      {children}
    </Pressable>
  )
}

export function GlassButton({
  icon,
  label,
  onPress
}: {
  icon: IconName
  label: string
  onPress: () => void
}) {
  const s = useStyles(make)
  return (
    <Press style={s.glass} onPress={onPress} accessibilityLabel={label}>
      <Icon name={icon} size={21} />
    </Press>
  )
}

export function Button({
  label,
  onPress,
  quiet,
  danger,
  disabled,
  style
}: {
  label: string
  onPress: () => void
  quiet?: boolean
  danger?: boolean
  disabled?: boolean
  style?: StyleProp<ViewStyle>
}) {
  const s = useStyles(make)
  const color: StyleProp<TextStyle> = danger ? s.danger : quiet ? s.quietText : s.buttonText
  return (
    <Press style={[s.button, quiet && s.quiet, style]} onPress={onPress} disabled={disabled}>
      <Text style={[s.buttonLabel, color]} numberOfLines={2}>
        {label}
      </Text>
    </Press>
  )
}

/** Choices beside each other, of which one is taken, or several if `value` is a list. */
export function Pills<T extends string>({
  items,
  value,
  onPick
}: {
  items: { value: T; label: string }[]
  value: T | T[]
  onPick: (value: T) => void
}) {
  const s = useStyles(make)
  return (
    <View style={s.pills}>
      {items.map((item) => {
        const on = Array.isArray(value) ? value.includes(item.value) : item.value === value
        return (
          <Press
            key={item.value}
            style={[s.pill, on && s.pillOn]}
            onPress={() => onPick(item.value)}
            accessibilityState={{ selected: on }}
          >
            <Text style={[s.pillText, on && s.pillTextOn]}>{item.label}</Text>
          </Press>
        )
      })}
    </View>
  )
}

const styles = StyleSheet.create({
  fade: { position: 'absolute', left: 0, right: 0, bottom: 0 },
  over: { top: 0, bottom: 'auto', transform: [{ scaleY: -1 }] },
  pressed: { opacity: 0.62 },
  disabled: { opacity: 0.48 }
})

const make = (t: Theme) =>
  StyleSheet.create({
    glass: {
      width: 44,
      height: 44,
      borderRadius: 22,
      alignItems: 'center',
      justifyContent: 'center',
      backgroundColor: t.glassVeil,
      borderWidth: 1,
      borderColor: t.glassRim
    },
    button: {
      minHeight: 46,
      borderRadius: 23,
      paddingHorizontal: 18,
      paddingVertical: 10,
      alignItems: 'center',
      justifyContent: 'center',
      backgroundColor: t.actionFill
    },
    quiet: { backgroundColor: t.composerControl },
    buttonLabel: { fontSize: 15, fontWeight: '500', textAlign: 'center' },
    buttonText: { color: t.onActionFill },
    quietText: { color: t.textPrimary },
    danger: { color: t.answerCardDestructiveText },
    pills: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
    pill: {
      paddingHorizontal: 15,
      paddingVertical: 9,
      borderRadius: 20,
      backgroundColor: t.composerControl
    },
    pillOn: { backgroundColor: t.surfaceBright },
    pillText: { fontSize: 14, lineHeight: 19, color: t.textPrimary },
    pillTextOn: { color: t.onCreateActionFill }
  })
