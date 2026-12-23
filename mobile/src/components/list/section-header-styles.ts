import { spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet } from '../../theme/themed-styles'

// Only ListGroup imports this, so it rides in ListGroup's page chunk.
export const sectionHeaderStylesSheet = themedStyleSheet((colors) => ({
  header: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.xsm,
    // LIST_ROW_PADDING: headers line up with the row text.
    paddingHorizontal: spacing.lg,
    paddingTop: spacing.lg,
    paddingBottom: spacing.sm
  },
  row: { alignItems: 'stretch', paddingTop: 0, paddingBottom: 0 },
  // pair's auto right margin takes the free width, so centring only moves the chevron and action vertically.
  band: {
    minHeight: 44,
    justifyContent: 'center',
    paddingTop: spacing.lg,
    paddingBottom: spacing.xs
  },
  // 16 + 22 + 6 = 44 pt: exact 44 pt touch band with balanced 6 pt gap above the group card.
  lgBand: { paddingBottom: spacing.xsm },
  chevron: { minWidth: 44, alignItems: 'flex-end' },
  label: { flex: 1, minWidth: 0, flexDirection: 'row', alignItems: 'center', gap: spacing.xsm },
  pair: {
    flexDirection: 'row',
    alignItems: 'baseline',
    gap: spacing.xsm,
    flexShrink: 1,
    minWidth: 0,
    marginRight: 'auto'
  },
  first: { paddingTop: spacing.sm },
  pressed: { opacity: 0.6 },
  title: { ...type.navSubtitle, fontWeight: '500', color: colors.textSecondary, flexShrink: 1 },
  lg: { ...type.sectionHeaderProminent, color: colors.textPrimary, flexShrink: 1 },
  count: { ...type.footnote, color: colors.textMuted, fontVariant: ['tabular-nums'] }
}))
