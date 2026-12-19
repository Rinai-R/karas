import { spacing } from '../../../../theme/mobile-theme'
import { themedStyleSheet } from '../../../../theme/themed-styles'

export const sessionOptionPickerStylesSheet = themedStyleSheet(() => ({
  sheet: {
    paddingBottom: spacing.xs
  },
  sheetFill: {
    flex: 1,
    minHeight: 0
  },
  header: {
    marginTop: -spacing.xs
  },
  pageTop: {
    height: spacing.sm
  }
}))
