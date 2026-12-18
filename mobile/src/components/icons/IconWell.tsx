import type { LucideIcon } from 'lucide-react-native'
import { StyleSheet, View } from 'react-native'
import { radii, spacing } from '../../theme/mobile-theme'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'

export const ICON_WELL_SIZE = 30
/** Separator inset aligning with row text after a 30 pt icon well. */
export const LIST_WELL_INSET = spacing.lg + ICON_WELL_SIZE + spacing.md

/** Quiet monochrome icon container for grouped rows and sheets. */
export function IconWell({
  icon: Icon,
  emphasized = false,
  size = ICON_WELL_SIZE
}: {
  icon: LucideIcon
  /** Uses inverted neutral ink for the primary option in a picker sheet. */
  emphasized?: boolean
  size?: number
}) {
  const colors = useMobileColors()
  const glyphSize = Math.round(size * 0.56)
  return (
    <View
      style={[
        styles.well,
        {
          width: size,
          height: size,
          backgroundColor: emphasized ? colors.createActionFill : colors.iconWellFill,
          borderColor: emphasized ? 'transparent' : colors.borderSubtle
        }
      ]}
    >
      <Icon
        size={glyphSize}
        color={emphasized ? colors.onCreateActionFill : colors.textPrimary}
        strokeWidth={1.65}
      />
    </View>
  )
}

const styles = StyleSheet.create({
  well: {
    borderRadius: radii.tile,
    borderWidth: StyleSheet.hairlineWidth,
    alignItems: 'center',
    justifyContent: 'center'
  }
})
