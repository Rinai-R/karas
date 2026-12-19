import { radii, spacing } from '../../../../theme/mobile-theme'
import { themedStyleSheet } from '../../../../theme/themed-styles'
import {
  COMPOSER_CONTROL_SIZE,
  COMPOSER_LINE_HEIGHT,
  MESSAGE_PADDING_VERTICAL,
  composerInputStylesSheet
} from '../../../../components/composer-input/composer-input-styles'

/** Space above the composer box; the queue box above reaches through it. */
export const COMPOSER_INSET_TOP = 6
/** How far a box docked on the composer's top edge reaches under it, past its rounded corners. */
export const COMPOSER_TUCK = 12

/** The box's edge, top and bottom, which its eased height counts. */
export const COMPOSER_BOX_EDGE = 1
/**
 * Concentric inset inside the 1 pt box edge so the 38 pt round controls (r = 19) share
 * the outer radii.floating (24) corner centre: 1 + 4 + 19 = 24, giving a 48 pt capsule.
 */
export const COMPOSER_PILL_GAP = radii.floating - COMPOSER_CONTROL_SIZE / 2 - COMPOSER_BOX_EDGE
// The field's 2 pt text inset sits inside this, so its line centres on the 38 pt row.
const PILL_FIELD_TOP =
  COMPOSER_PILL_GAP + (COMPOSER_CONTROL_SIZE - COMPOSER_LINE_HEIGHT) / 2 - MESSAGE_PADDING_VERTICAL

export const mobileNativeChatComposerStylesSheet = themedStyleSheet((colors, scheme) => ({
  composerInset: {
    paddingHorizontal: spacing.lg,
    paddingTop: COMPOSER_INSET_TOP,
    paddingBottom: spacing.xsm
  },
  // Outer GlassSurface draws the frosted blur, subtle hairline rim, and shadow.
  barGlass: { width: '100%' },
  // Framed box for callers that mount the composer directly on a surface without GlassSurface.
  bar: {
    ...composerInputStylesSheet.resolve(scheme).box,
    padding: 0,
    justifyContent: 'flex-end'
  },
  // Animated frame inside GlassSurface: transparent 1 pt edge keeps collapse height math exact
  // without doubling GlassSurface's hairline, and clips cleanly to radii.floating mid-transition.
  barInGlass: {
    borderRadius: radii.floating,
    borderWidth: COMPOSER_BOX_EDGE,
    borderColor: 'transparent',
    backgroundColor: 'transparent',
    padding: 0,
    justifyContent: 'flex-end'
  },
  // The controls stay on the concentric 5 pt outer inset in both states; expanding moves only the field.
  barContent: {
    flexShrink: 0,
    paddingTop: spacing.sm,
    paddingHorizontal: COMPOSER_PILL_GAP,
    paddingBottom: COMPOSER_PILL_GAP
  },
  // The 48 pt capsule keeps the same controls on focus.
  barContentPill: { paddingTop: COMPOSER_PILL_GAP },
  // Optical horizontal inset for expanded field, context line, and attachments inside the 24 pt top corners.
  expandedInset: { paddingHorizontal: spacing.xs },
  pillField: {
    position: 'absolute',
    left: COMPOSER_PILL_GAP + COMPOSER_CONTROL_SIZE + COMPOSER_PILL_GAP,
    top: PILL_FIELD_TOP,
    // Over the action row, whose leading side would otherwise take the field's taps.
    zIndex: 1
  },
  pillFieldWithOptions: {
    left: 2 * (COMPOSER_PILL_GAP + COMPOSER_CONTROL_SIZE) + spacing.sm
  },
  pillPlaceholder: {
    position: 'absolute',
    top: 0,
    left: 0,
    color: colors.textMuted,
    // Taps pass through to the field.
    pointerEvents: 'none'
  },
  pillActionRow: { marginTop: 0 },
  expandedActionRow: { marginTop: spacing.xsm },
  leadingExtras: { flex: 1, minWidth: 0 },
  leadingExtrasRow: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    alignItems: 'center',
    gap: spacing.xsm
  },
  trailingControls: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  leadingControls: {
    flex: 1,
    minWidth: 0,
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm
  }
}))
