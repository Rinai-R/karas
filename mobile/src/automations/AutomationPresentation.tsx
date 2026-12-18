import {
  CircleAlert,
  CircleCheck,
  CircleDashed,
  CircleMinus,
  Clock3,
  type LucideIcon
} from 'lucide-react-native'
import type { ReactNode } from 'react'
import { ActivityIndicator, Text, View } from 'react-native'
import { MotionPressable } from '../components/MotionPressable'
import { MobileSwitch } from '../components/controls/MobileSwitch'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import type { MobileAutomationRow, MobileAutomationRun } from './automation-reply-schema'
import { runMatchesOutcome } from './automation-run-presentation'
import { automationStylesSheet } from './automation-styles'

/** Sibling targets keep the schedule switch independent of the detail link. */
export function AutomationTaskRow(props: {
  row: MobileAutomationRow
  subtitle: string
  titleContent?: ReactNode
  subtitleContent?: ReactNode
  warning: boolean
  enabled: boolean
  disabled: boolean
  onToggle: (row: MobileAutomationRow, enabled: boolean) => void
  onOpen: () => void
}) {
  const styles = useThemedStyles(automationStylesSheet)
  const t = useMobileTranslation()
  const { name } = props.row.automation
  return (
    <View style={styles.task}>
      <MotionPressable
        accessibilityRole="button"
        accessibilityLabel={`${name}, ${props.subtitle}`}
        style={styles.taskLink}
        onPress={props.onOpen}
      >
        <Text numberOfLines={1} style={styles.taskName}>
          {props.titleContent ?? name}
        </Text>
        <Text numberOfLines={1} style={[styles.subtitle, props.warning && styles.warning]}>
          {props.subtitleContent ?? props.subtitle}
        </Text>
      </MotionPressable>
      <MobileSwitch
        accessibilityLabel={t('automations.mobile.runOnSchedule', 'Run {{name}} on schedule', {
          name
        })}
        value={props.enabled}
        onValueChange={(enabled) => props.onToggle(props.row, enabled)}
        disabled={props.disabled}
      />
    </View>
  )
}

export function AutomationIcon({ icon: Icon, error }: { icon: LucideIcon; error?: boolean }) {
  const styles = useThemedStyles(automationStylesSheet)
  const colors = useMobileColors()
  return (
    <View style={styles.icon}>
      <Icon size={17} strokeWidth={1.8} color={error ? colors.statusRed : colors.textPrimary} />
    </View>
  )
}

export function AutomationRunIcon({ run }: { run: MobileAutomationRun }) {
  if (run.status === 'dispatch_failed') {
    return <AutomationIcon icon={CircleAlert} error />
  }
  const icon =
    run.status === 'completed'
      ? CircleCheck
      : runMatchesOutcome(run, 'active')
        ? Clock3
        : runMatchesOutcome(run, 'skipped')
          ? CircleMinus
          : CircleDashed
  return <AutomationIcon icon={icon} />
}

export function AutomationAction(props: {
  label: string
  primary?: boolean
  busy?: boolean
  disabled?: boolean
  onPress: () => void
}) {
  const styles = useThemedStyles(automationStylesSheet)
  const colors = useMobileColors()
  const disabled = props.disabled || props.busy
  return (
    <MotionPressable
      accessibilityLabel={props.label}
      accessibilityRole="button"
      accessibilityState={{ disabled, busy: props.busy }}
      disabled={disabled}
      onPress={props.onPress}
      style={[styles.action, props.primary && styles.primary, disabled && styles.disabled]}
    >
      {props.busy ? (
        <ActivityIndicator color={props.primary ? colors.onCreateActionFill : colors.textPrimary} />
      ) : null}
      <Text style={[styles.actionText, props.primary && styles.primaryText]}>{props.label}</Text>
    </MotionPressable>
  )
}
