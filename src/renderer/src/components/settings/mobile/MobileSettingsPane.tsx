import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsRow, SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { MobilePane } from './MobilePane'
import { MobileRemoteLink } from './pairing/MobileRemoteLink'
import { RemoteMobilePairingPane } from './pairing/RemoteMobilePairingPane'
import { SettingsHostScopeUnavailableNotice } from '../host-scope/SettingsHostScopePicker'
import {
  LOCAL_SETTINGS_HOST_SCOPE,
  type SettingsHostScope
} from '../host-scope/settings-host-scope'
import { isPairedWebClientWindow } from '@/app-shell/chrome/desktop-window-chrome'
import {
  getMobileOverviewSearchEntry,
  getMobileSidebarShortcutSearchEntry
} from './mobile-settings-search'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { Button } from '../../ui/button'
import { openAppHttpLink } from '@/lib/browser/navigation/app-http-link-open'
import { appStoreActions } from '@/store/actions'

const IOS_SETUP_URL = 'https://github.com/Rinai-R/karas/blob/main/mobile/README.md'
const KARAS_ANDROID_APK_URL = 'https://github.com/Rinai-R/karas/releases'

export function MobileSettingsPane({
  hostScope = LOCAL_SETTINGS_HOST_SCOPE,
  hostName = null
}: {
  hostScope?: SettingsHostScope
  /** The paired server the phone would control; null for this computer. */
  hostName?: string | null
}): React.JSX.Element {
  const t = useTranslate()
  const showMobileButton = useAppStoreKey(
    'settings',
    (settings) => settings?.showMobileButton === true
  )
  const updateSettings = appStoreActions.updateSettings
  const remoteEnvironmentId =
    hostScope.target.kind === 'environment' && !isPairedWebClientWindow()
      ? hostScope.target.environmentId
      : null

  return (
    <>
      <SearchableSetting
        title={t('auto.components.settings.MobileSettingsPane.e7a3ae8c4e', 'Mobile')}
        description={t(
          'auto.components.settings.MobileSettingsPane.174f4a3c6d',
          'Control terminals and agents from your phone.'
        )}
        keywords={getMobileOverviewSearchEntry().keywords}
      >
        <SettingsRow
          label={t('auto.components.settings.MobileSettingsPane.e7a3ae8c4e', 'Mobile')}
          description={
            hostName === null
              ? t(
                  'auto.components.settings.MobileSettingsPane.174f4a3c6d',
                  'Control terminals and agents from your phone.'
                )
              : t(
                  'components.settings.mobile.remoteHostDescription',
                  'Control terminals and agents on {{host}} from your phone.',
                  { host: hostName }
                )
          }
          control={
            <>
              <Button
                variant="ghost-muted-inset"
                size="xs"
                onClick={(event) => openAppHttpLink(IOS_SETUP_URL, { event })}
              >
                {t('auto.components.settings.MobileSettingsPane.b5a2ed83ff', 'iOS setup')}
              </Button>
              <Button
                variant="ghost-muted-inset"
                size="xs"
                onClick={(event) => openAppHttpLink(KARAS_ANDROID_APK_URL, { event })}
              >
                {t('auto.components.settings.MobileSettingsPane.androidApkLabel', 'Android APK')}
              </Button>
            </>
          }
        />
      </SearchableSetting>

      <SearchableSetting
        title={t(
          'auto.components.settings.MobileSettingsPane.49089c92b3',
          'Show Karas Mobile button'
        )}
        description={t(
          'auto.components.settings.MobileSettingsPane.682293cadf',
          'Show the Karas Mobile button at the top of the left sidebar.'
        )}
        keywords={getMobileSidebarShortcutSearchEntry().keywords}
      >
        {/* Why: the in-page removal toast points users to Settings > Mobile. */}
        <SettingsSwitchRow
          label={t(
            'auto.components.settings.MobileSettingsPane.49089c92b3',
            'Show Karas Mobile button'
          )}
          description={t(
            'auto.components.settings.MobileSettingsPane.d4f2b65f30',
            'Show the Karas Mobile shortcut in the sidebar.'
          )}
          checked={showMobileButton}
          onChange={() => updateSettings({ showMobileButton: !showMobileButton })}
        />
      </SearchableSetting>
      {remoteEnvironmentId !== null ? (
        !hostScope.available ? (
          <div className="py-4">
            <SettingsHostScopeUnavailableNotice />
          </div>
        ) : (
          <RemoteMobilePairingPane key={remoteEnvironmentId} environmentId={remoteEnvironmentId} />
        )
      ) : !isPairedWebClientWindow() && window.api.mobile.remoteLink ? (
        <MobileRemoteLink invoke={window.api.mobile.remoteLink}>
          <MobilePane />
        </MobileRemoteLink>
      ) : (
        <MobilePane />
      )}
    </>
  )
}
