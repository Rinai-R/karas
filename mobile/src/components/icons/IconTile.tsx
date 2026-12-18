import type { LucideIcon } from 'lucide-react-native'
import { StyleSheet, View } from 'react-native'
import { spacing } from '../../theme/mobile-theme'

export const ICON_TILE_SIZE = 30
/** Separator inset aligning with row text after a 30 pt icon tile. */
export const LIST_TILE_INSET = spacing.lg + ICON_TILE_SIZE + spacing.md

/** Rounded colored icon tile with a subtle top highlight and crisp white glyph. */
export function IconTile({
  icon: Icon,
  color,
  size = ICON_TILE_SIZE
}: {
  icon: LucideIcon
  color: string
  size?: number
}) {
  const radius = Math.round(size * 0.25)
  const glyphSize = Math.round(size * 0.58)
  return (
    <View
      style={[
        styles.tile,
        {
          width: size,
          height: size,
          borderRadius: radius,
          backgroundColor: color
        }
      ]}
    >
      <View
        pointerEvents="none"
        style={[StyleSheet.absoluteFill, styles.sheen, { borderRadius: radius }]}
      />
      <Icon size={glyphSize} color="#ffffff" strokeWidth={2.1} />
    </View>
  )
}

const styles = StyleSheet.create({
  tile: {
    alignItems: 'center',
    justifyContent: 'center',
    overflow: 'hidden'
  },
  sheen: {
    borderTopWidth: StyleSheet.hairlineWidth,
    borderColor: 'rgba(255, 255, 255, 0.28)'
  }
})
