import { radii, spacing, type } from '../../../../theme/mobile-theme'
import { themedStyleSheet } from '../../../../theme/themed-styles'
const CARD_PADDING = spacing.lg
const BUTTON_MIN_HEIGHT = 46
const MIN_TOUCH_TARGET = 44
export const MORE_ICON_SIZE = 18
export const permissionStylesSheet = themedStyleSheet((colors) => ({
  card: {
    backgroundColor: colors.sheetGroup,
    borderColor: colors.borderSubtle
  },
  status: {
    ...type.buttonCompact,
    lineHeight: type.rowTitle.lineHeight,
    color: colors.statusAmberText
  },
  request: { ...type.chatBody, color: colors.textPrimary },
  scroll: { paddingHorizontal: CARD_PADDING, paddingTop: CARD_PADDING },
  scrollContent: { gap: spacing.sm },
  moreButton: {
    width: MIN_TOUCH_TARGET,
    height: MIN_TOUCH_TARGET,
    alignItems: 'center',
    justifyContent: 'center',
    marginVertical: (type.rowTitle.lineHeight - MIN_TOUCH_TARGET) / 2
  },
  moreButtonFlushEnd: { marginEnd: -(MIN_TOUCH_TARGET - MORE_ICON_SIZE) / 2 },
  answersScroll: { flexGrow: 0, flexShrink: 1 },
  answers: { paddingHorizontal: CARD_PADDING },
  twoButtonRow: { flexDirection: 'row', gap: spacing.md, marginTop: spacing.md },
  twoButton: { flex: 1, minWidth: 0, paddingHorizontal: spacing.sm },
  options: { marginTop: spacing.sm, gap: spacing.sm },
  option: {
    minHeight: BUTTON_MIN_HEIGHT,
    borderRadius: radii.pill,
    backgroundColor: colors.translucentFill
  },
  optionPrimary: { backgroundColor: colors.textPrimary },
  optionTitle: { textAlign: 'center' },
  optionTitlePrimary: { color: colors.bgBase, fontWeight: '600' },
  optionTitleDestructive: { color: colors.statusAmberText },
  footer: {
    marginTop: spacing.sm,
    paddingLeft: CARD_PADDING,
    paddingRight: CARD_PADDING,
    paddingBottom: CARD_PADDING
  },
  footerAboveReply: { paddingBottom: 0 },
  bottomPad: { height: CARD_PADDING }
}))
