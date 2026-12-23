import { useId, useState } from 'react'
import { toast } from 'sonner'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { usesCustomNotificationSound } from '../../../../../shared/notifications/notification-settings-types'
import { Slider } from '../../ui/slider'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectSeparator,
  SelectTrigger,
  SelectValue
} from '../../ui/select'
import { Upload } from 'lucide-react'
import { getNotificationSoundOptions } from '@/components/notifications/notification-sound-options'
import { NOTIFICATION_SOUND_SETTING_ID } from './notifications-advanced-search'
import { useMountedRef } from '@/hooks/useMountedRef'
import { useTranslate } from '@/i18n/use-translate'

const CHOOSE_CUSTOM_SOUND_VALUE = 'choose-custom-file'

type NotificationSoundSelectValue =
  | GlobalSettings['notifications']['customSoundId']
  | typeof CHOOSE_CUSTOM_SOUND_VALUE

function isNotificationSoundId(
  value: NotificationSoundSelectValue
): value is GlobalSettings['notifications']['customSoundId'] {
  return value !== CHOOSE_CUSTOM_SOUND_VALUE
}

type NotificationSoundSectionProps = {
  notificationSettings: GlobalSettings['notifications']
  notificationsEnabled: boolean
  volumeDraft: number
  onVolumeDraftChange: (value: number) => void
  onVolumeCommit: (value: number) => void
  onUpdateNotificationSettings: (updates: Partial<GlobalSettings['notifications']>) => Promise<void>
}

export function NotificationSoundSection({
  notificationSettings,
  notificationsEnabled,
  volumeDraft,
  onVolumeDraftChange,
  onVolumeCommit,
  onUpdateNotificationSettings
}: NotificationSoundSectionProps): React.JSX.Element {
  const t = useTranslate()
  const mountedRef = useMountedRef()
  const [isPickingSound, setIsPickingSound] = useState(false)
  const soundLabelId = useId()

  const previewSound = async (
    customSoundId: GlobalSettings['notifications']['customSoundId']
  ): Promise<void> => {
    if (!usesCustomNotificationSound(customSoundId)) {
      return
    }
    const result = await window.api.notifications.playSound({
      force: true,
      volume: volumeDraft
    })
    if (!result.played) {
      toast.error(
        t(
          'auto.components.settings.NotificationsPane.0fadad17ce',
          'Notification sound could not be played'
        )
      )
    }
  }

  const handleChooseCustomSound = async (): Promise<void> => {
    setIsPickingSound(true)
    try {
      const soundPath = await window.api.shell.pickAudio()
      if (soundPath) {
        await onUpdateNotificationSettings({ customSoundId: 'custom', customSoundPath: soundPath })
        await previewSound('custom')
      }
    } finally {
      if (mountedRef.current) {
        setIsPickingSound(false)
      }
    }
  }

  const handleSoundSelect = async (value: NotificationSoundSelectValue): Promise<void> => {
    if (!isNotificationSoundId(value)) {
      await handleChooseCustomSound()
      return
    }
    await onUpdateNotificationSettings({ customSoundId: value })
    await previewSound(value)
  }

  const selectedSoundId = notificationSettings.customSoundId
  const soundOptions = getNotificationSoundOptions(notificationSettings.customSoundPath)
  const volumeLabel = t(
    'auto.components.settings.notifications.search.fe11c91724',
    'Notification volume'
  )

  return (
    <>
      <SettingsRow
        id={NOTIFICATION_SOUND_SETTING_ID}
        labelId={soundLabelId}
        label={t('auto.components.settings.NotificationsPane.b3c7207c8f', 'Notification sound')}
        description={t(
          'auto.components.settings.NotificationsPane.2a2033c388',
          'Choose the alert Karas plays when a desktop notification is delivered.'
        )}
        note={
          notificationSettings.customSoundPath ? (
            <p
              className="break-all font-mono text-xs text-muted-foreground"
              title={notificationSettings.customSoundPath}
            >
              {t('auto.components.settings.NotificationsPane.4aa5085cd7', 'Custom:')}{' '}
              {notificationSettings.customSoundPath}
            </p>
          ) : null
        }
        control={
          <Select
            value={selectedSoundId}
            disabled={!notificationsEnabled || isPickingSound}
            onValueChange={(value) => void handleSoundSelect(value as NotificationSoundSelectValue)}
          >
            <SelectTrigger size="sm" aria-labelledby={soundLabelId}>
              <SelectValue
                placeholder={t(
                  'auto.components.settings.NotificationsPane.c258cb96dc',
                  'Choose notification sound'
                )}
              />
            </SelectTrigger>
            <SelectContent align="end">
              {soundOptions.map((option) => {
                const OptionIcon = option.icon
                return (
                  <SelectItem key={option.id} value={option.id}>
                    <OptionIcon className="size-4" />
                    <span className="truncate">{option.title}</span>
                  </SelectItem>
                )
              })}
              <SelectSeparator />
              <SelectItem value={CHOOSE_CUSTOM_SOUND_VALUE}>
                <Upload className="size-4" />
                <span>
                  {notificationSettings.customSoundPath
                    ? t(
                        'auto.components.settings.NotificationsPane.0b8141ed49',
                        'Change custom file'
                      )
                    : t(
                        'auto.components.settings.NotificationsPane.38e3bbeb25',
                        'Choose custom file'
                      )}
                </span>
              </SelectItem>
            </SelectContent>
          </Select>
        }
      />
      {usesCustomNotificationSound(selectedSoundId) ? (
        <SettingsRow
          label={volumeLabel}
          control={
            <div className="flex items-center gap-2.5">
              <Slider
                className="w-36"
                value={[volumeDraft]}
                min={0}
                max={100}
                step={5}
                disabled={!notificationsEnabled}
                thumbLabels={[volumeLabel]}
                onValueChange={([value]) => onVolumeDraftChange(value)}
                onValueCommit={([value]) => onVolumeCommit(value)}
              />
              <span className="w-10 text-right font-mono text-xs tabular-nums text-muted-foreground">
                {volumeDraft}%
              </span>
            </div>
          }
        />
      ) : null}
    </>
  )
}
