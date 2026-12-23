import { ScrollView, Text, View } from 'react-native'
import { Check, MessagesSquare, Terminal } from 'lucide-react-native'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import type { MobileOnboardingStep } from './mobile-onboarding-plan'
import { mobileOnboardingStylesSheet } from './mobile-onboarding-styles'
import { NotificationOnboardingPreview } from './NotificationOnboardingPreview'
import { SheetPrimaryButton } from '../components/sheets/SheetPrimaryButton'
import { SheetSecondaryButton } from '../components/sheets/SheetSecondaryButton'
import type { MobileSessionView } from '../storage/session-view-preferences'
import { useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'

export type NotificationOnboardingChoice = 'enable' | 'skip'
export type MobileOnboardingBusyChoice = MobileSessionView | NotificationOnboardingChoice | null

type Props = {
  step: MobileOnboardingStep
  width: number
  active: boolean
  busyChoice: MobileOnboardingBusyChoice
  error: string | null
  onSessionChoice: (view: MobileSessionView) => void
  onNotificationChoice: (choice: NotificationOnboardingChoice) => void
}

export function MobileOnboardingPage({
  step,
  width,
  active,
  busyChoice,
  error,
  onSessionChoice,
  onNotificationChoice
}: Props) {
  const styles = useThemedStyles(mobileOnboardingStylesSheet)
  const t = useMobileTranslation()
  const busy = busyChoice !== null
  const isSessionView = step === 'session-view'

  return (
    <ScrollView
      style={[styles.page, { width }]}
      contentContainerStyle={styles.pageContent}
      showsVerticalScrollIndicator={false}
      accessibilityElementsHidden={!active}
      importantForAccessibility={active ? 'auto' : 'no-hide-descendants'}
    >
      <View style={[styles.content, !isSessionView && styles.notificationContent]}>
        {isSessionView ? <SessionPreview /> : <NotificationOnboardingPreview active={active} />}
        <Text accessibilityRole="header" style={styles.title}>
          {isSessionView
            ? t('onboarding.onboardingPage.sessionViewTitle', 'How should sessions open?')
            : t(
                'onboarding.onboardingPage.notificationsTitle',
                'Don’t miss when an agent needs you'
              )}
        </Text>
        <Text style={styles.body}>
          {isSessionView
            ? t(
                'onboarding.onboardingPage.sessionViewLine',
                'You can change this any time in Settings → Chat.'
              )
            : t(
                'onboarding.onboardingPage.notificationsLine',
                'Karas’s push service tells this phone when an agent finishes or needs you while your computer is idle.'
              )}
        </Text>
      </View>

      <View style={styles.footer}>
        {error ? (
          <Text style={styles.error} accessibilityRole="alert">
            {error}
          </Text>
        ) : null}
        {isSessionView ? (
          <SessionViewChoices busyChoice={busyChoice} disabled={busy} onChoice={onSessionChoice} />
        ) : (
          <NotificationChoices
            busyChoice={busyChoice}
            disabled={busy}
            onChoice={onNotificationChoice}
          />
        )}
      </View>
    </ScrollView>
  )
}

function SessionPreview() {
  const colors = useMobileColors()
  const styles = useThemedStyles(mobileOnboardingStylesSheet)
  const t = useMobileTranslation()
  return (
    <View
      style={styles.preview}
      pointerEvents="none"
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      aria-hidden
    >
      <View style={[styles.sample, styles.console]}>
        <Terminal size={20} color={styles.command.color} />
        <Text style={styles.command}>$ npm test</Text>
        <View style={styles.result}>
          <Check size={16} color={styles.passed.color} />
          <Text style={styles.passed}>
            {t('pullRequest.prChecksPresentation.passed_other', '{{count}} passed', { count: 42 })}
          </Text>
        </View>
      </View>
      <View style={[styles.sample, styles.bubble]}>
        <MessagesSquare size={20} color={colors.actionText} />
        <Text style={styles.summary}>
          {t('pullRequest.prActionsState.checksPassedLabel', 'Checks passed')}
        </Text>
        <View style={styles.line} />
        <View style={[styles.line, styles.shortLine]} />
      </View>
    </View>
  )
}

function SessionViewChoices({
  busyChoice,
  disabled,
  onChoice
}: {
  busyChoice: MobileOnboardingBusyChoice
  disabled: boolean
  onChoice: (view: MobileSessionView) => void
}) {
  const t = useMobileTranslation()
  return (
    <>
      <SheetPrimaryButton
        label={t('onboarding.onboardingPage.useChatUi', 'Use chat')}
        busy={busyChoice === 'chat'}
        disabled={disabled}
        onPress={() => onChoice('chat')}
      />
      <SheetSecondaryButton
        label={t('onboarding.onboardingPage.keepTerminal', 'Keep terminal')}
        accessibilityLabel={t(
          'onboarding.onboardingPage.openInTerminal',
          'Open sessions in the terminal'
        )}
        busy={busyChoice === 'terminal'}
        disabled={disabled}
        onPress={() => onChoice('terminal')}
      />
    </>
  )
}

function NotificationChoices({
  busyChoice,
  disabled,
  onChoice
}: {
  busyChoice: MobileOnboardingBusyChoice
  disabled: boolean
  onChoice: (choice: NotificationOnboardingChoice) => void
}) {
  const t = useMobileTranslation()
  return (
    <>
      <SheetPrimaryButton
        label={t('onboarding.onboardingPage.enableNotifications', 'Enable notifications')}
        busy={busyChoice === 'enable'}
        disabled={disabled}
        onPress={() => onChoice('enable')}
      />
      <SheetSecondaryButton
        label={t('onboarding.onboardingPage.notNow', 'Not now')}
        accessibilityLabel={t(
          'onboarding.onboardingPage.skipNotifications',
          'Skip notifications for now'
        )}
        busy={busyChoice === 'skip'}
        disabled={disabled}
        onPress={() => onChoice('skip')}
      />
    </>
  )
}
