import { themedStyleSheet } from '../theme/themed-styles'
import { COMPOSER_TEXT_SIZE } from '../components/composer-input/composer-input-styles'
import { LIST_ROW_PADDING } from '../components/list/ListGroup'
import { feedback, layout, radii, spacing, type, typography } from '../theme/mobile-theme'

export const automationStylesSheet = themedStyleSheet((colors) => ({
  screen: { flex: 1 },
  transparent: { backgroundColor: 'transparent' },
  headerButton: {
    width: 44,
    height: 44,
    alignItems: 'center',
    justifyContent: 'center',
    borderRadius: radii.pill,
    backgroundColor: colors.sheetGroup,
    borderColor: colors.cardTopRim,
    borderWidth: 1,
    boxShadow: '0px 4px 12px rgba(15, 28, 56, 0.08)'
  },
  task: { flexDirection: 'row', alignItems: 'center', paddingRight: 14 },
  taskLink: {
    flex: 1,
    minWidth: 0,
    minHeight: 72,
    justifyContent: 'center',
    gap: 4,
    paddingVertical: spacing.md,
    paddingHorizontal: 14
  },
  taskName: { ...type.rowTitle, fontWeight: '600', color: colors.textPrimary },
  subtitle: { ...type.rowSubtitle, color: colors.textSecondary },
  warning: { color: colors.statusRed },
  icon: {
    width: 30,
    height: 30,
    alignItems: 'center',
    justifyContent: 'center',
    borderRadius: 10,
    backgroundColor: colors.translucentFill
  },
  hero: {
    color: colors.textPrimary,
    fontSize: 23,
    fontWeight: '700',
    lineHeight: 31,
    letterSpacing: -0.4,
    marginTop: spacing.md
  },
  note: { color: colors.textSecondary, fontSize: 14, lineHeight: 21, marginTop: spacing.lg },
  facts: { marginTop: 20 },
  actions: { marginTop: 20, gap: spacing.md },
  action: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: spacing.sm,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.md,
    minHeight: 48,
    borderRadius: radii.pill,
    backgroundColor: colors.translucentFill
  },
  actionText: {
    ...type.rowTitle,
    fontWeight: '600',
    color: colors.textPrimary,
    textAlign: 'center'
  },
  primary: { backgroundColor: colors.createActionFill },
  primaryText: { color: colors.onCreateActionFill },
  disabled: { opacity: feedback.disabledOpacity },
  // On the page's text edge, as the groups under it are.
  tabs: {
    marginHorizontal: layout.screenInset,
    marginTop: spacing.sm,
    backgroundColor: colors.bgPanel
  },
  // Settings-style pages: sections carry their own spacing, as SettingsScreen's do.
  grouped: {
    flexGrow: 1,
    paddingHorizontal: 20,
    paddingTop: spacing.lg,
    paddingBottom: spacing.xl
  },
  meta: { color: colors.textSecondary, fontSize: typography.metaSize, lineHeight: 18 },
  error: { color: colors.statusRed, fontSize: typography.bodySize, lineHeight: 21 },
  // Text starts where row titles do: the row inset less the field's 1 pt edge. The filled grey reads on sheets and plain pages.
  input: {
    paddingVertical: spacing.md,
    paddingHorizontal: LIST_ROW_PADDING - 1,
    borderRadius: radii.control,
    backgroundColor: colors.translucentFill,
    fontSize: COMPOSER_TEXT_SIZE,
    minHeight: 44
  },
  multiline: { minHeight: 120, textAlignVertical: 'top' },
  placeField: { marginTop: spacing.sm },
  output: { color: colors.textSecondary, fontSize: 13, lineHeight: 19 }
}))
