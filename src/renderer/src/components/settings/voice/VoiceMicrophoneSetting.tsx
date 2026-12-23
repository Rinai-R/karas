import { useCallback, useMemo, useState } from 'react'
import { toast } from 'sonner'
import type { VoiceSettings } from '../../../../../shared/speech/speech-types'
import { Button } from '../../ui/button'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../ui/select'
import {
  buildVoiceMicrophoneSelectOptions,
  microphoneDeviceIdFromSelectValue,
  resolveMicrophoneDevice
} from '@/components/dictation/microphone-devices'
import { useMountedRef } from '@/hooks/useMountedRef'
import { translate } from '@/i18n/i18n'
import { useTranslate } from '@/i18n/use-translate'
import { useUiLanguageRevision } from '@/i18n/use-ui-language-revision'
import { extractIpcErrorMessage } from '@/runtime/errors/ipc-error'
import { useVoiceMicrophoneDevices } from './use-voice-microphone-devices'
import {
  isMicrophonePermissionDenied,
  microphoneAccessErrorMessage
} from './voice-microphone-error'

type VoiceMicrophoneSettingProps = {
  voiceSettings: VoiceSettings
  onUpdateVoiceSettings: (updates: Partial<VoiceSettings>) => void
}

export function VoiceMicrophoneSetting({
  voiceSettings,
  onUpdateVoiceSettings
}: VoiceMicrophoneSettingProps): React.JSX.Element {
  const t = useTranslate()
  const languageRevision = useUiLanguageRevision()
  // Rescan when dictation enables because permission and real device labels may arrive with that toggle.
  const { devices, devicesKnown, refreshDevices } = useVoiceMicrophoneDevices(voiceSettings.enabled)
  const [accessPending, setAccessPending] = useState(false)
  const [accessError, setAccessError] = useState<string | null>(null)
  const mountedRef = useMountedRef()

  // A generic stream grants discovery even when the saved device is stale.
  const openStreamAndRefreshDevices = useCallback(async (): Promise<void> => {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true })
    stream.getTracks().forEach((track) => track.stop())
    await refreshDevices()
  }, [refreshDevices])

  const requestMicrophoneAccess = useCallback(async (): Promise<void> => {
    if (typeof navigator === 'undefined' || !navigator.mediaDevices?.getUserMedia) {
      return
    }
    setAccessPending(true)
    setAccessError(null)
    try {
      try {
        await openStreamAndRefreshDevices()
        return
      } catch (error) {
        if (!isMicrophonePermissionDenied(error)) {
          throw error
        }
      }

      let result: Awaited<ReturnType<typeof window.api.developerPermissions.request>>
      try {
        result = await window.api.developerPermissions.request({ id: 'microphone' })
      } catch (error) {
        // Strip this IPC error’s wrapper; microphone reopen never happened, so do not report an open failure.
        if (mountedRef.current) {
          setAccessError(
            extractIpcErrorMessage(
              error,
              translate(
                'auto.components.settings.VoicePane.ad5d036ecc',
                'Could not request microphone permission. Voice dictation was not enabled.'
              )
            )
          )
        }
        return
      }
      if (!mountedRef.current) {
        return
      }
      if (result.status !== 'granted') {
        setAccessError(
          result.openedSystemSettings
            ? translate(
                'auto.components.settings.VoiceMicrophoneSetting.openedSystemSettings',
                'Opened macOS Privacy & Security. Grant microphone access, then try again.'
              )
            : translate(
                'auto.components.settings.VoiceMicrophoneSetting.permissionDenied',
                'Microphone access is blocked. Grant it in your system settings, then try again.'
              )
        )
        return
      }
      await openStreamAndRefreshDevices()
      if (mountedRef.current) {
        toast.success(
          translate(
            'auto.components.settings.VoicePane.cd9fe37556',
            'Microphone permission granted'
          )
        )
      }
    } catch (error) {
      if (mountedRef.current) {
        setAccessError(microphoneAccessErrorMessage(error))
      }
    } finally {
      if (mountedRef.current) {
        setAccessPending(false)
      }
    }
  }, [mountedRef, openStreamAndRefreshDevices])

  const { options, selectedValue } = useMemo(
    () =>
      buildVoiceMicrophoneSelectOptions({
        devices,
        devicesKnown,
        preferredDeviceId: voiceSettings.microphoneDeviceId,
        preferredDeviceLabel: voiceSettings.microphoneDeviceLabel,
        systemDefaultLabel: t(
          'auto.components.settings.VoiceMicrophoneSetting.systemDefault',
          'System default'
        ),
        unavailableSuffix: t(
          'auto.components.settings.VoiceMicrophoneSetting.unavailable',
          'unavailable'
        )
      }),
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- translate() reads the UI language implicitly.
    [
      devices,
      devicesKnown,
      voiceSettings.microphoneDeviceId,
      voiceSettings.microphoneDeviceLabel,
      languageRevision,
      t
    ]
  )

  const showAccessHint = voiceSettings.enabled && devices.length === 0
  const microphoneMissing =
    voiceSettings.enabled &&
    resolveMicrophoneDevice({
      devices: devicesKnown ? devices : null,
      preferredDeviceId: voiceSettings.microphoneDeviceId,
      preferredDeviceLabel: voiceSettings.microphoneDeviceLabel
    }).kind === 'missing'

  const label = t('auto.components.settings.VoiceMicrophoneSetting.label', 'Microphone')

  return (
    <SettingsRow
      label={label}
      note={
        <>
          {microphoneMissing ? (
            <p className="text-xs text-status-warning-text">
              {t(
                'components.settings.voice.input.missing',
                '{{microphone}} isn’t connected. Using the system default until it’s back.',
                {
                  microphone:
                    voiceSettings.microphoneDeviceLabel ||
                    t('components.settings.voice.setup.savedMicrophone', 'Your microphone')
                }
              )}
            </p>
          ) : null}
          {showAccessHint && (
            <div className="flex flex-wrap items-center gap-2 pt-1">
              {accessError ? (
                <p className="text-xs text-destructive" role="alert">
                  {accessError}
                </p>
              ) : (
                <p className="text-xs text-muted-foreground">
                  {t(
                    'auto.components.settings.VoiceMicrophoneSetting.accessHint',
                    'Allow microphone access to list input devices.'
                  )}
                </p>
              )}
              <Button
                variant="outline"
                size="sm"
                className="h-6 px-2 text-xs"
                disabled={accessPending}
                onClick={() => void requestMicrophoneAccess()}
              >
                {t('auto.components.settings.VoiceMicrophoneSetting.allowAccess', 'Allow access')}
              </Button>
            </div>
          )}
        </>
      }
      control={
        <Select
          value={selectedValue}
          disabled={!voiceSettings.enabled}
          onOpenChange={(open) => {
            if (open) {
              void refreshDevices()
            }
          }}
          onValueChange={(value) => {
            const deviceId = microphoneDeviceIdFromSelectValue(value)
            if (!deviceId) {
              onUpdateVoiceSettings({
                microphoneDeviceId: null,
                microphoneDeviceLabel: null
              })
              return
            }
            const match = devices.find((device) => device.deviceId === deviceId)
            onUpdateVoiceSettings({
              microphoneDeviceId: deviceId,
              microphoneDeviceLabel: match?.label ?? voiceSettings.microphoneDeviceLabel
            })
          }}
        >
          <SelectTrigger
            size="sm"
            className="h-auto! text-left whitespace-normal wrap-anywhere"
            aria-label={label}
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent align="end">
            {options.map((option) => (
              <SelectItem key={option.value} value={option.value}>
                {option.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      }
    />
  )
}
