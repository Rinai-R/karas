import { memo } from 'react'
import { StyleSheet, Text, View } from 'react-native'
import { MotionPressable } from '../components/MotionPressable'
import { StatusDot } from '../components/feedback/StatusDot'
import { Presence } from '../components/motion/AutoHeight'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { radii, spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import type { MobileSessionController } from './use-mobile-session-controller'

/** The header handles brief drops. A locked chat also names the affected host beside its composer. */
export const MobileSessionConnectionBanner = memo(function MobileSessionConnectionBanner({
  controller: c,
  connectionIssue
}: {
  controller: MobileSessionController
  connectionIssue: boolean
}) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(stylesSheet)
  const escalatedOutage =
    connectionIssue &&
    (c.connectionEscalated || c.showConnectionRetry || c.presentedConnState === 'disconnected')
  const stalled = !connectionIssue && c.hostRequestStalled
  const composerNotice =
    c.showNativeChat &&
    c.nativeChatOverlayInputLockReason === 'disconnected' &&
    !c.nativeChatController.nativeChatSession.readFailedFinally &&
    (c.connectionEscalated || c.lastConnectedAt !== null)
  const shown = !c.showOfflineState && (stalled || (escalatedOutage && !composerNotice))
  const failure = escalatedOutage && c.connectionEscalated
  const { hostId, forceReconnectHost } = c
  const retry = hostId && forceReconnectHost && escalatedOutage && c.showConnectionRetry
  return (
    <View pointerEvents={shown && retry ? 'box-none' : 'none'} style={styles.overlay}>
      <Presence animateHeight={false}>
        {shown && (
          <View
            style={styles.notice}
            accessibilityRole={failure ? 'alert' : undefined}
            accessibilityLiveRegion={failure ? 'assertive' : 'polite'}
          >
            <StatusDot
              state={stalled ? 'reconnecting' : c.statusDot.state}
              verdict={stalled ? undefined : c.statusDot.verdict}
            />
            <Text style={styles.message}>
              {stalled
                ? t('common.waitingForHost', 'Waiting for host…')
                : (c.connectionStatusLabel ?? c.terminalSummary)}
            </Text>
            {retry ? (
              <MotionPressable
                accessibilityRole="button"
                style={styles.retry}
                onPress={() => void forceReconnectHost(hostId)}
              >
                <Text style={styles.action}>{t('common.retry', 'Retry')}</Text>
              </MotionPressable>
            ) : null}
          </View>
        )}
      </Presence>
    </View>
  )
})

const stylesSheet = themedStyleSheet((colors) => ({
  // Out of flow so connection changes never refit a terminal or shift the transcript.
  overlay: { position: 'absolute', top: 0, alignSelf: 'center', maxWidth: '100%', zIndex: 20 },
  notice: {
    marginHorizontal: spacing.md,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.sm,
    borderRadius: radii.pill,
    backgroundColor: colors.floatingChromeFill,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.floatingCardBorder
  },
  message: { ...type.footnote, flexShrink: 1, color: colors.textSecondary },
  retry: {
    minWidth: 44,
    minHeight: 44,
    alignItems: 'center',
    justifyContent: 'center',
    marginVertical: -spacing.sm
  },
  action: { ...type.buttonCompact, color: colors.textPrimary }
}))
