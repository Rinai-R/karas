import {
  readHostOwnedSetting,
  type HostOwnedSettings
} from '../../../../../../shared/settings/host-owned-settings'
import { useTranslate } from '@/i18n/use-translate'
import type { SettingsHostScope } from '../../host-scope/settings-host-scope'
import {
  getHostSettingUpdateFailedMessage,
  useServerSettingValue,
  useSettingsHostLabel,
  type HostSetting,
  type HostSettingsReply
} from '../../host-scope/use-host-setting'

type HostTerminalThemeSettings = Pick<
  HostOwnedSettings,
  'terminalThemeDark' | 'terminalThemeLight' | 'terminalUseSeparateLightTheme'
>

export type ServerTerminalThemes = {
  hostLabel: string
  setting: HostSetting<HostTerminalThemeSettings>
  update: (updates: Partial<HostTerminalThemeSettings>) => void
  retry: () => void
}

function readHostTerminalThemes(
  settings: HostSettingsReply
): HostTerminalThemeSettings | undefined {
  const terminalThemeDark = readHostOwnedSetting(settings, 'terminalThemeDark')
  const terminalThemeLight = readHostOwnedSetting(settings, 'terminalThemeLight')
  const terminalUseSeparateLightTheme = readHostOwnedSetting(
    settings,
    'terminalUseSeparateLightTheme'
  )
  if (
    terminalThemeDark === undefined ||
    terminalThemeLight === undefined ||
    terminalUseSeparateLightTheme === undefined
  ) {
    return undefined
  }
  return { terminalThemeDark, terminalThemeLight, terminalUseSeparateLightTheme }
}

/** A remote host's terminal themes via settings.get / settings.update; a null scope reads nothing. */
export function useServerTerminalThemes(hostScope: SettingsHostScope | null): ServerTerminalThemes {
  const t = useTranslate()
  const hostLabel = useSettingsHostLabel(hostScope?.target ?? { kind: 'local' })
  const { setting, update, retry } = useServerSettingValue({
    environmentId:
      hostScope?.available && hostScope.target.kind === 'environment'
        ? hostScope.target.environmentId
        : null,
    read: readHostTerminalThemes,
    updateFailedMessage: getHostSettingUpdateFailedMessage(hostLabel, t)
  })
  return {
    hostLabel,
    setting,
    retry,
    update: (updates) => {
      if (setting.state === 'ready') {
        void update(updates, { ...setting.value, ...updates })
      }
    }
  }
}
