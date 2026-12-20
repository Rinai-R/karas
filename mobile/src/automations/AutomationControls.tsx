import { useMobileTranslation } from '../i18n/use-mobile-translation'
import type { ReactNode } from 'react'
import { MobileSegmentedControl } from '../components/controls/MobileSegmentedControl'
import { ChevronLeft, Plus } from 'lucide-react-native'
import { describeLoadError } from '../components/feedback/load-error-description'
import { MobileLoadErrorState } from '../components/feedback/MobileStateView'
import { MotionPressable } from '../components/MotionPressable'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import { SettingsNote } from '../settings/settings-screen-frame'
import { ListGroup } from '../components/list/ListGroup'
import { automationStylesSheet as stylesSheet } from './automation-styles'
import { useThemedStyles } from '../theme/themed-styles'
import { HostUpdateNotice } from '../host-update-notice/HostUpdateNotice'

export type AutomationHeaderBar = {
  page?: { title: string; onBack: () => void }
  trailing?: ReactNode
}

export function AutomationHeaderButton(props: {
  action: 'new' | 'back'
  disabled?: boolean
  onPress: () => void
}) {
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const back = props.action === 'back'
  const Icon = back ? ChevronLeft : Plus
  return (
    <MotionPressable
      accessibilityRole="button"
      accessibilityLabel={
        back
          ? t('automations.mobile.back', 'Back')
          : t('automations.mobile.newAutomation', 'New automation')
      }
      accessibilityState={{ disabled: props.disabled }}
      onPress={props.onPress}
      disabled={props.disabled}
      hitSlop={2}
      style={[styles.headerButton, props.disabled && styles.disabled]}
    >
      <Icon size={back ? 21 : 22} color={colors.textPrimary} strokeWidth={1.8} />
    </MotionPressable>
  )
}

/** Above the content: offline, a failed action, or a list that never loaded. */
export function AutomationCatalogNotes(props: {
  connected: boolean
  error: string | null
  /** The error is a computer too old for phone automations. */
  hostOutdated: boolean
  failedLoad: boolean
  onRetry: (() => void) | null
}) {
  const t = useMobileTranslation()
  return (
    <>
      {!props.connected ? (
        <SettingsNote>
          {t('automations.mobile.offlineSaved', 'Offline. Showing saved automations.')}
        </SettingsNote>
      ) : null}
      {props.hostOutdated ? (
        <ListGroup>
          <HostUpdateNotice
            variant="row"
            feature={t('automations.mobile.needsNewerOrca', 'Needed to run automations here')}
          />
        </ListGroup>
      ) : props.failedLoad ? (
        <MobileLoadErrorState error={props.error} onRetry={props.onRetry} />
      ) : props.error ? (
        <SettingsNote error>{describeLoadError(props.error, t).message}</SettingsNote>
      ) : null}
    </>
  )
}

// The bar's Automations / Runs switch, inset like Source Control's.
export function AutomationTabs(props: {
  selected: 'automations' | 'runs'
  onSelect: (tab: 'automations' | 'runs') => void
  disabled: boolean
}) {
  const styles = useThemedStyles(stylesSheet)
  const t = useMobileTranslation()
  return (
    <MobileSegmentedControl
      fill
      tabs
      style={styles.tabs}
      segments={[
        { value: 'automations', label: t('automations.mobile.automations', 'Automations') },
        { value: 'runs', label: t('automations.mobile.runs', 'Runs') }
      ]}
      selected={props.selected}
      onSelect={props.onSelect}
      disabled={props.disabled}
    />
  )
}
