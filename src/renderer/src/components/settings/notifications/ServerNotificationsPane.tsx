import { useTranslate } from '@/i18n/use-translate'
import { useAppStateValue } from '@/store/retained-views/app-state-view'
import type { HostNotificationSettings } from '../../../../../shared/notifications/notification-settings-types'
import { Button } from '../../ui/button'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { useServerSettingValue, type HostSettingsReply } from '../host-scope/use-host-setting'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'

function readHostNotificationSettings(
  settings: HostSettingsReply
): HostNotificationSettings | undefined {
  const value = settings.hostNotifications
  return value &&
    typeof value.enabled === 'boolean' &&
    typeof value.agentTaskComplete === 'boolean' &&
    typeof value.agentNeedsInput === 'boolean' &&
    typeof value.terminalBell === 'boolean'
    ? {
        enabled: value.enabled,
        agentTaskComplete: value.agentTaskComplete,
        agentNeedsInput: value.agentNeedsInput,
        terminalBell: value.terminalBell
      }
    : undefined
}

/** A server's own switches: they decide which of its agents' alerts it sends, including phone pushes. */
export function ServerNotificationsPane({
  environmentId
}: {
  environmentId: string
}): React.JSX.Element {
  const t = useTranslate()
  const hostName = useAppStateValue(
    (state) => state.runtimeEnvironments.find((entry) => entry.id === environmentId)?.name
  )
  const host = hostName ?? t('components.settings.notifications.server.fallbackHost', 'this server')
  const { setting, update, retry } = useServerSettingValue({
    environmentId,
    read: readHostNotificationSettings,
    updateFailedMessage: t(
      'components.settings.notifications.server.updateFailed',
      "Couldn't update notifications on {{host}}.",
      { host }
    )
  })
  const values = setting.state === 'ready' ? setting.value : null
  const change = (key: keyof HostNotificationSettings, checked: boolean): void => {
    if (values) {
      void update({ hostNotifications: { [key]: checked } })
    }
  }
  return (
    <SettingsGroup title={t('settings.pages.notifications.desktopGroup', 'Desktop notifications')}>
      {setting.state === 'error' && (
        <div
          role="alert"
          className="flex items-center justify-between gap-3 py-2 text-xs text-muted-foreground"
        >
          <span>
            {t(
              'components.settings.notifications.server.loadFailed',
              "Couldn't load notifications from {{host}}.",
              { host }
            )}
          </span>
          <Button type="button" size="sm" variant="outline" onClick={retry}>
            {t('components.settings.notifications.server.retry', 'Try again')}
          </Button>
        </div>
      )}
      <SettingsSwitchRow
        label={t('settings.pages.notifications.enabled', 'Allow desktop notifications')}
        description={
          setting.state === 'unsupported'
            ? t(
                'components.settings.notifications.server.unsupported',
                'Update Karas on {{host}} to change its notifications here.',
                { host }
              )
            : t(
                'components.settings.notifications.server.enabledDescription',
                'Alerts {{host}} sends for its agents and terminals, including pushes to your phones.',
                { host }
              )
        }
        checked={values?.enabled ?? false}
        disabled={!values}
        onChange={(checked) => change('enabled', checked)}
      />
      <SettingsSwitchRow
        label={t('settings.pages.notifications.agentNeedsInput', 'Agent needs input')}
        checked={values?.agentNeedsInput ?? false}
        disabled={!values?.enabled}
        onChange={(checked) => change('agentNeedsInput', checked)}
      />
      <SettingsSwitchRow
        label={t('settings.pages.notifications.agentTaskComplete', 'Agent finishes work')}
        checked={values?.agentTaskComplete ?? false}
        disabled={!values?.enabled}
        onChange={(checked) => change('agentTaskComplete', checked)}
      />
      <SettingsSwitchRow
        label={t('settings.pages.notifications.terminalBell', 'Terminal bell')}
        checked={values?.terminalBell ?? false}
        disabled={!values?.enabled}
        onChange={(checked) => change('terminalBell', checked)}
      />
    </SettingsGroup>
  )
}
