import { StyleSheet } from 'react-native'
import { feedback, radii, spacing, typography } from '../../theme/mobile-theme'
import { themedStyleSheet } from '../../theme/themed-styles'

const FLOATING_CONTROLS_BOTTOM = spacing.md
const LOAD_EARLIER_HEIGHT = 44
const RETRY_PILL_HEIGHT = 28

export const stylesSheet = themedStyleSheet((colors, scheme) => ({
  hidden: { display: 'none' },
  gestureRoot: { flex: 1 },
  root: {
    flex: 1,
    backgroundColor: 'transparent'
  },
  inputLockStatusRow: {
    flexDirection: 'row',
    alignSelf: 'center',
    alignItems: 'center',
    maxWidth: '100%',
    gap: spacing.sm,
    paddingHorizontal: spacing.lg,
    paddingBottom: spacing.xs
  },
  reconnect: {
    minHeight: 44,
    justifyContent: 'center',
    paddingHorizontal: spacing.md,
    borderRadius: radii.pill,
    backgroundColor: colors.floatingChromeFill
  },
  inputLockStatus: {
    flexShrink: 1,
    color: colors.textSecondary,
    fontSize: typography.metaSize
  },
  sendError: {
    alignItems: 'center',
    paddingHorizontal: spacing.md,
    paddingBottom: spacing.xs
  },
  sendErrorRow: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm
  },
  sendErrorText: {
    flexShrink: 1,
    color: colors.statusRed,
    fontSize: typography.metaSize,
    fontWeight: '600'
  },
  floatingControls: {
    position: 'absolute',
    right: spacing.md,
    bottom: FLOATING_CONTROLS_BOTTOM,
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm
  },
  listWrap: {
    flex: 1,
    position: 'relative'
  },
  // Clear of the edge fades at either end.
  listContent: {
    paddingVertical: spacing.lg,
    flexGrow: 1
  },
  fab: {
    width: 44,
    height: 44,
    borderRadius: radii.pill,
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: colors.floatingChromeFill,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.floatingCardBorder,
    boxShadow:
      scheme === 'dark'
        ? '0px 6px 18px rgba(3, 6, 14, 0.42)'
        : '0px 4px 14px rgba(15, 28, 56, 0.10)'
  },
  loadEarlier: {
    alignItems: 'center',
    justifyContent: 'center',
    height: LOAD_EARLIER_HEIGHT
  },
  loadEarlierFailed: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm,
    paddingHorizontal: spacing.md
  },
  retryPill: {
    justifyContent: 'center',
    height: RETRY_PILL_HEIGHT,
    paddingHorizontal: spacing.md,
    borderRadius: radii.pill,
    backgroundColor: colors.floatingChromeFill,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.floatingCardBorder
  },
  retryPillPressed: {
    opacity: feedback.pressedOpacity
  },
  retryPillLabel: {
    color: colors.textSecondary,
    fontSize: typography.metaSize,
    fontWeight: '600'
  },
  loadEarlierFailedText: {
    flexShrink: 1,
    color: colors.textMuted,
    fontSize: typography.metaSize,
    textAlign: 'center'
  }
}))
