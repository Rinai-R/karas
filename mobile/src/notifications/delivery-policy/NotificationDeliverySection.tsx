import { Bell, EyeOff, Monitor, ShieldCheck, Volume2, type LucideIcon } from 'lucide-react-native'
import { IconWell, LIST_WELL_INSET } from '../../components/icons/IconWell'
import { ListRow } from '../../components/list/ListGroup'
import { MobileSwitch } from '../../components/controls/MobileSwitch'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { SettingsSection } from '../../settings/settings-screen-frame'
import type { NotificationDeliveryPreferences } from './notification-delivery-preferences'

type Props = {
  value: NotificationDeliveryPreferences
  disabled?: boolean
  onChange: (value: NotificationDeliveryPreferences) => void
  onPreview: () => void
}

export function NotificationDeliverySection({ value, disabled, onChange, onPreview }: Props) {
  const t = useMobileTranslation()
  const row = (
    key: keyof NotificationDeliveryPreferences,
    icon: LucideIcon,
    label: string,
    hint?: string
  ) => (
    <ListRow
      key={key}
      title={label}
      leading={<IconWell icon={icon} />}
      wrapTitle
      subtitle={hint}
      accessory={
        <MobileSwitch
          accessibilityLabel={label}
          testID={`notification-${key}`}
          value={value[key]}
          disabled={disabled}
          onValueChange={(enabled) => onChange({ ...value, [key]: enabled })}
        />
      }
    />
  )
  return (
    <>
      <SettingsSection
        title={t('notifications.notificationDeliverySection.alerts', 'Alerts')}
        separatorInset={LIST_WELL_INSET}
      >
        {row(
          'onlyWhenAgentNeedsInput',
          ShieldCheck,
          t(
            'notifications.notificationDeliverySection.onlyWhenAgentNeedsInput',
            'Only when an agent needs me'
          ),
          t(
            'notifications.notificationDeliverySection.needsMeHint',
            'Permissions and questions only'
          )
        )}
        {row(
          'sound',
          Volume2,
          t('notifications.notificationDeliverySection.sound', 'Notification sound')
        )}
      </SettingsSection>
      <SettingsSection
        title={t('notifications.notificationDeliverySection.quiet', 'Quiet mode')}
        separatorInset={LIST_WELL_INSET}
        footer={t(
          'notifications.notificationDeliverySection.pauseFooter',
          'Alerts pause after 7 days without opening this app.'
        )}
      >
        {row(
          'onlyWhenDesktopAway',
          Monitor,
          t(
            'notifications.notificationDeliverySection.onlyWhenAwayFromComputer',
            'Only when I’m away'
          ),
          t('notifications.notificationDeliverySection.awayHint', 'Idle for 3 minutes or locked')
        )}
        {row(
          'suppressWhileViewing',
          EyeOff,
          t(
            'notifications.notificationDeliverySection.notWhileViewing',
            'Not for the workspace I’m viewing'
          )
        )}
        <ListRow
          key="preview"
          leading={<IconWell icon={Bell} />}
          title={t('settings.notificationPreview.view', 'View notification preview')}
          wrapTitle
          navigates
          onPress={onPreview}
        />
      </SettingsSection>
    </>
  )
}
