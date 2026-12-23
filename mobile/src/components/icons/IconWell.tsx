import type { LucideIcon } from 'lucide-react-native'
import { StyleSheet, View } from 'react-native'
import { spacing } from '../../theme/mobile-theme'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'

export const ICON_WELL_SIZE = 29
/** Separator inset aligning with row text after an icon well. */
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
  const glyphSize = Math.round(size * 0.62)
  return (
    <View
      style={[
        styles.well,
        {
          width: size,
          height: size,
          backgroundColor: emphasized ? colors.createActionFill : colors.iconWellFill
        }
      ]}
    >
      <Icon
        size={glyphSize}
        color={emphasized ? colors.onCreateActionFill : colors.wellInk}
        strokeWidth={1.65}
      />
    </View>
  )
}

const styles = StyleSheet.create({
  well: {
    borderRadius: 9,
    alignItems: 'center',
    justifyContent: 'center'
  }
})
