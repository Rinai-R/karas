import { memo } from 'react'
import { AutomationTaskRow } from '../../automations/AutomationPresentation'
import { automationRowSubtitle } from '../../automations/AutomationList'
import type { MobileAutomationRow } from '../../automations/automation-reply-schema'
import { intlLocaleFor } from '../../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../../i18n/use-mobile-translation'

export const MobileHomeAutomationRow = memo(function MobileHomeAutomationRow(props: {
  row: MobileAutomationRow
  target: string | undefined
  enabled: boolean
  disabled: boolean
  onToggle: (row: MobileAutomationRow, enabled: boolean) => void
  onOpen: (row: MobileAutomationRow) => void
}) {
  const t = useMobileTranslation()
  const intlLocale = intlLocaleFor(useMobileUiLocale())
  const { subtitle, orphan } = automationRowSubtitle(props.row, props.target, t, intlLocale)
  return (
    <AutomationTaskRow
      row={props.row}
      subtitle={subtitle}
      warning={orphan}
      enabled={props.enabled}
      disabled={props.disabled}
      onToggle={props.onToggle}
      onOpen={() => props.onOpen(props.row)}
    />
  )
})
