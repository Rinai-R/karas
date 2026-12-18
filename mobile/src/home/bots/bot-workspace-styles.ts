import { radii, spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet } from '../../theme/themed-styles'
export const workspaceStylesSheet = themedStyleSheet((colors) => ({
  screen: { flex: 1 },
  nav: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: spacing.md,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.sm
  },
  round: {
    width: 44,
    height: 44,
    borderRadius: radii.pill,
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: colors.glassVeil
  },
  picker: {
    flexDirection: 'row',
    alignItems: 'center',
    flexShrink: 1,
    gap: spacing.sm,
    minHeight: 44,
    paddingLeft: spacing.sm,
    paddingRight: spacing.md,
    borderRadius: radii.pill,
    backgroundColor: colors.glassVeil
  },
  pickerName: { ...type.navTitle, color: colors.textPrimary, flexShrink: 1 },
  search: {
    ...type.rowTitle,
    flex: 1,
    minHeight: 44,
    paddingHorizontal: spacing.md,
    backgroundColor: colors.glassVeil,
    borderRadius: radii.pill,
    color: colors.textPrimary
  },
  content: { paddingHorizontal: spacing.lgx, paddingTop: spacing.md, paddingBottom: spacing.xxl },
  title: { ...type.pageTitle, fontSize: 28, lineHeight: 36, color: colors.textPrimary },
  totals: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', marginTop: spacing.xs },
  total: { flexDirection: 'row', alignItems: 'center' },
  totalButton: { flexDirection: 'row', alignItems: 'center', minHeight: 44, gap: spacing.xs },
  number: { ...type.navTitle, color: colors.textPrimary, fontVariant: ['tabular-nums'] },
  dot: {
    width: 3,
    height: 3,
    borderRadius: radii.pill,
    backgroundColor: colors.textMuted,
    marginHorizontal: spacing.md
  },
  amber: { color: colors.statusAmberText, fontWeight: '600' },
  green: { color: colors.statusGreen },
  failed: { color: colors.statusRed },
  section: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm,
    minHeight: 44,
    marginTop: spacing.xsm
  },
  heading: { ...type.sectionHeaderProminent, color: colors.textPrimary },
  secondary: { ...type.rowSubtitle, color: colors.textSecondary },
  topics: {
    backgroundColor: colors.glassVeil,
    borderRadius: radii.surface,
    paddingHorizontal: spacing.md
  },
  topic: { flexDirection: 'row', alignItems: 'center', gap: spacing.md },
  topicDivider: { borderTopWidth: 1, borderTopColor: colors.separator },
  preview: { flex: 1 },
  unread: { width: 9, height: 9, borderRadius: radii.pill, backgroundColor: colors.surfaceBright },
  workerHeading: { marginTop: spacing.md },
  filter: {
    flexDirection: 'row',
    alignItems: 'center',
    marginLeft: 'auto',
    gap: spacing.xsm,
    minHeight: 44,
    flexShrink: 1
  },
  clear: {
    flexDirection: 'row',
    gap: spacing.sm,
    alignItems: 'center',
    alignSelf: 'flex-start',
    borderRadius: radii.pill,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
    backgroundColor: colors.glassVeil
  },
  worker: { flexDirection: 'row', alignItems: 'flex-start', gap: spacing.sm },
  signal: { paddingTop: spacing.lg },
  details: { flex: 1, minWidth: 0, gap: spacing.xs, paddingVertical: spacing.md },
  divider: { borderBottomColor: colors.separator, borderBottomWidth: 1 },
  row: { flexDirection: 'row', alignItems: 'center', gap: spacing.xsm },
  primary: { ...type.rowTitle, flex: 1, fontWeight: '600', color: colors.textPrimary },
  meta: { ...type.meta, color: colors.textSecondary, flexShrink: 1 },
  time: { ...type.meta, color: colors.textSecondary, marginLeft: 'auto' },
  line: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm, minHeight: 48 }
}))
