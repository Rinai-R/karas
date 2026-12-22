import { StyleSheet } from 'react-native'
import { feedback, radii, spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet } from '../../theme/themed-styles'

export const topicStyles = themedStyleSheet((colors) => ({
  screen: { flex: 1, paddingHorizontal: spacing.lg },
  nav: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm, paddingVertical: spacing.sm },
  title: { ...type.navTitle, flex: 1, color: colors.textPrimary },
  round: {
    width: 44,
    height: 44,
    alignItems: 'center',
    justifyContent: 'center',
    borderRadius: radii.pill,
    backgroundColor: colors.glassVeil
  },
  row: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm, minHeight: 44 },
  meta: { ...type.meta, color: colors.textSecondary, flexShrink: 1 },
  action: { ...type.buttonCompact, color: colors.textPrimary },
  details: { flex: 1, minWidth: 0, gap: spacing.xxs },
  secondary: { ...type.rowSubtitle, color: colors.textSecondary },
  notice: {
    ...type.rowSubtitle,
    color: colors.textSecondary,
    flexShrink: 1,
    paddingVertical: spacing.sm
  },
  pinned: {
    borderRadius: radii.control,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
    backgroundColor: colors.sheetGroup
  },
  history: { paddingVertical: spacing.md, gap: spacing.md },
  author: { ...type.chatAuthor, color: colors.textPrimary, flexShrink: 1 },
  byline: { flexDirection: 'row', gap: spacing.sm, alignItems: 'center' },
  message: { alignSelf: 'flex-start', maxWidth: '90%', gap: spacing.xs },
  own: { alignSelf: 'flex-end', alignItems: 'flex-end' },
  bubble: {
    borderRadius: radii.surface,
    padding: spacing.md,
    gap: spacing.xsm,
    backgroundColor: colors.glassVeil
  },
  ownBubble: { backgroundColor: colors.iconWellFill },
  body: { ...type.chatBody, color: colors.textPrimary },
  quote: {
    borderLeftColor: colors.textMuted,
    borderLeftWidth: 2,
    paddingLeft: spacing.sm,
    gap: spacing.xxs
  },
  artifact: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm,
    backgroundColor: colors.sheetGroup,
    borderRadius: radii.control,
    padding: spacing.sm
  },
  path: { ...type.codeDense, color: colors.textSecondary },
  sheet: { paddingHorizontal: spacing.lg, paddingBottom: spacing.md },
  member: {
    paddingVertical: spacing.sm,
    borderTopWidth: StyleSheet.hairlineWidth,
    borderColor: colors.separator
  },
  composer: {
    backgroundColor: colors.glassVeil,
    borderRadius: radii.floating,
    padding: spacing.xsm,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.floatingCardBorder
  },
  field: {
    ...type.field,
    color: colors.textPrimary,
    flex: 1,
    minHeight: 44,
    maxHeight: 120,
    paddingVertical: spacing.sm
  },
  send: { backgroundColor: colors.createActionFill },
  disabled: { opacity: feedback.disabledOpacity },
  chips: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm, paddingHorizontal: spacing.sm },
  chip: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.xs,
    maxWidth: '100%',
    minHeight: 36,
    paddingHorizontal: spacing.sm,
    backgroundColor: colors.iconWellFill,
    borderRadius: radii.pill
  }
}))
