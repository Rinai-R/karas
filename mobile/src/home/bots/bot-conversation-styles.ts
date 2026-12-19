import { layout, radii, spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet } from '../../theme/themed-styles'
export const botConversationStyles = themedStyleSheet((colors) => ({
  fill: { flex: 1 },
  empty: { flex: 1, justifyContent: 'center', alignItems: 'center', padding: spacing.xl },
  header: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: spacing.md,
    paddingHorizontal: layout.screenInset,
    paddingVertical: spacing.sm
  },
  circle: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  middle: { flexShrink: 1 },
  pill: {
    flexDirection: 'row',
    height: 44,
    paddingLeft: spacing.sm,
    paddingRight: spacing.md,
    gap: spacing.sm,
    alignItems: 'center'
  },
  title: { ...type.navTitle, color: colors.textPrimary, flexShrink: 1 },
  dot: {
    position: 'absolute',
    right: -1,
    bottom: 0,
    width: 10,
    height: 10,
    borderRadius: 5,
    borderWidth: 1,
    borderColor: colors.bgPanel
  },
  badge: { position: 'absolute', right: 3, top: 3, width: 9, height: 9, borderRadius: 5 },
  activity: {
    minHeight: 44,
    alignSelf: 'center',
    justifyContent: 'center',
    paddingHorizontal: layout.screenInset
  },
  activityPill: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.xsm,
    paddingVertical: spacing.xsm,
    paddingHorizontal: spacing.md,
    borderRadius: radii.pill,
    backgroundColor: colors.iconWellFill
  },
  activityText: { ...type.sectionHeader, color: colors.textPrimary, flexShrink: 1 },
  heading: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingBottom: spacing.lg,
    paddingHorizontal: spacing.sm
  },
  headingText: { ...type.detailTitle, color: colors.textPrimary },
  close: {
    backgroundColor: colors.translucentFill,
    borderRadius: 18,
    height: 34,
    width: 34,
    alignItems: 'center',
    justifyContent: 'center'
  },
  row: {
    flexDirection: 'row',
    alignItems: 'flex-start',
    borderRadius: radii.floating,
    gap: spacing.md,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.lg
  },
  current: { backgroundColor: colors.translucentFill },
  offline: { opacity: 0.55 },
  copy: { flex: 1, gap: 6 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  name: { ...type.button, color: colors.textPrimary, flex: 1 },
  meta: { ...type.meta, color: colors.textSecondary, flexShrink: 1 },
  pending: { color: colors.agentQuestionText },
  preview: { ...type.rowSubtitle, color: colors.textSecondary },
  directory: {
    minHeight: 52,
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.md,
    paddingHorizontal: spacing.md
  }
}))
