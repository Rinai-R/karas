import { getProviderAccountsOwnerKey } from '@/runtime/provider-accounts/observations/runtime-provider-accounts-client'
import { wslHostDistroForTarget } from '@/runtime/provider-accounts/ownership/wsl-host-account-owner'
import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import { AccountsPane } from '../accounts/AccountsPane'
import { CliSection } from '../cli/install/CliSection'
import { DEVELOPER_PERMISSIONS_OVERVIEW_ID } from '../developer-permissions/developer-permissions-search'
import { SettingsNavigationRow } from '../form-controls/SettingsNavigationRow'
import { getDesktopPlatformFromUserAgent } from '../general/GeneralPane'
import { GeneralSupportStarAction } from '../general/GeneralSupportSection'
import { SettingsHostScopeUnavailableNotice } from '../host-scope/SettingsHostScopePicker'
import { LOCAL_SETTINGS_HOST_SCOPE } from '../host-scope/settings-host-scope'
import { PrivacyPane } from '../privacy/PrivacyPane'
import { SettingsSection } from '../section-layout/SettingsSection'
import { GeneralUpdateSettingsSection } from '../updates/GeneralUpdateSettingsSection'
import type { SettingsRenderContext } from './settings-render-context'

function renderAccounts(context: SettingsRenderContext): React.JSX.Element {
  const { model, terminal } = context
  if (!model.settingsHostScope.available) {
    return <SettingsHostScopeUnavailableNotice />
  }
  const wslHostDistro = wslHostDistroForTarget(
    model.settingsHostScope.target,
    model.runtimeEnvironments
  )
  return wslHostDistro ? (
    // A WSL host's karasd has no account services; this desktop owns its distro's accounts.
    <AccountsPane
      key={wslHostDistro ?? getProviderAccountsOwnerKey(model.settingsHostScope.target)}
      nativeAccounts={model.nativeAccounts}
      onAccountLocationChange={model.releaseNativeAccounts}
      settings={model.settings}
      updateSettings={model.updateSettings}
      updateSettingsOrThrow={model.updateSettingsOrThrow}
      hostScope={LOCAL_SETTINGS_HOST_SCOPE}
      wslHostDistro={wslHostDistro}
      wslSupportedPlatform={terminal.localWslSupportedPlatform}
      wslAvailable={terminal.localWindowsRuntimeCapabilities.wslAvailable}
      wslDistros={terminal.localWindowsRuntimeCapabilities.wslDistros}
      wslCapabilitiesLoading={terminal.localWindowsRuntimeCapabilities.isLoading}
    />
  ) : (
    <AccountsPane
      key={wslHostDistro ?? getProviderAccountsOwnerKey(model.settingsHostScope.target)}
      nativeAccounts={model.nativeAccounts}
      onAccountLocationChange={model.releaseNativeAccounts}
      settings={model.settings}
      updateSettings={model.updateSettings}
      updateSettingsOrThrow={model.updateSettingsOrThrow}
      hostScope={model.settingsHostScope}
      wslSupportedPlatform={terminal.runtimeWslSupportedPlatform}
      wslAvailable={terminal.windowsTerminalCapabilities.wslAvailable}
      wslDistros={terminal.windowsTerminalCapabilities.wslDistros}
      wslCapabilitiesLoading={terminal.windowsTerminalCapabilities.isLoading}
      accountOwnerPlatform={terminal.windowsTerminalCapabilities.hostPlatform}
    />
  )
}

export function renderSystemSettingsSection(
  context: SettingsRenderContext,
  t: Translate = translate
): React.JSX.Element {
  const { model, navigation, terminal, view, actions } = context
  return (
    <SettingsSection
      id="system"
      title={t('settings.navigation.systemPage', 'Accounts & System')}
      searchEntries={navigation.getSectionSearchEntries('system')}
    >
      {view.isSectionMounted('system') ? (
        <>
          <div id="accounts" className="scroll-mt-8">
            {renderAccounts(context)}
          </div>
          <CliSection
            currentPlatform={getDesktopPlatformFromUserAgent(navigator.userAgent)}
            settings={model.settings}
            wslSupportedPlatform={terminal.localWslSupportedPlatform}
            wslAvailable={terminal.localWindowsRuntimeCapabilities.wslAvailable}
            wslCapabilitiesLoading={terminal.localWindowsRuntimeCapabilities.isLoading}
          >
            {model.showDesktopOnlySettings && model.isMac ? (
              <div id={DEVELOPER_PERMISSIONS_OVERVIEW_ID}>
                <SettingsNavigationRow
                  title={t('auto.components.settings.Settings.65660d4548', 'macOS Permissions')}
                  onClick={() => void actions.scrollToSection('developer-permissions')}
                />
              </div>
            ) : null}
          </CliSection>
          <div id="updates" className="scroll-mt-8">
            <GeneralUpdateSettingsSection headerAction={<GeneralSupportStarAction />}>
              <div id="privacy" className="scroll-mt-8">
                <PrivacyPane />
              </div>
            </GeneralUpdateSettingsSection>
          </div>
        </>
      ) : null}
    </SettingsSection>
  )
}
