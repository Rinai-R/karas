import { DeveloperPermissionsPane } from '../developer-permissions/DeveloperPermissionsPane'
import { RuntimeEnvironmentsPane } from '../runtime-environments/catalog/RuntimeEnvironmentsPane'
import { RuntimeServersPageProvider } from '../runtime-environments/runtime-servers-page-context'
import { SshPane } from '../ssh/SshPane'
import { SshHostsHeaderSlot, SshHostsHeaderSlotProvider } from '../ssh/ssh-hosts-header-slot'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { SettingsSection } from '../section-layout/SettingsSection'
import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import { getSettingsHostServerName, type SettingsRenderContext } from './settings-render-context'
import { MobileSettingsPane } from '../mobile/MobileSettingsPane'
import { RuntimeShareComputerSection } from '../runtime-environments/pairing/runtime-share-computer-section'
import { isListedRemoteServer } from '../../../../../shared/remote-runtime/host-catalog/runtime-environments'

export function renderServersSettingsSection(
  context: SettingsRenderContext,
  t: Translate = translate
): React.JSX.Element {
  const { model, navigation, view } = context
  const desktop = model.showDesktopOnlySettings
  const mounted = view.isSectionMounted('servers')
  const serverName = desktop && mounted ? getSettingsHostServerName(model, t) : null
  return (
    <SettingsSection
      id="servers"
      title={t('settings.remoteControl.title', 'Remote Control')}
      searchEntries={navigation.getSectionSearchEntries('servers')}
      fullWidthDescriptionOnNarrow
    >
      {mounted ? (
        <SettingsGroup
          title={
            desktop ? t('settings.remoteControl.outbound', 'Control other devices') : undefined
          }
        >
          <RuntimeServersPageProvider>
            <RuntimeEnvironmentsPane
              settings={model.settings}
              setActiveRuntimeEnvironmentPreference={model.setActiveRuntimeEnvironmentPreference}
              allowLocalRuntime={desktop}
              addServerIntentSignal={model.remoteServerAddIntentSignal}
            />
          </RuntimeServersPageProvider>
          {desktop ? (
            <SshHostsHeaderSlotProvider>
              <div id="ssh" data-settings-section="ssh" className="scroll-mt-8">
                <SettingsRow
                  label={t('auto.components.settings.Settings.045db77e21', 'SSH hosts')}
                  description={t(
                    'settings.pages.remote.sshDescription',
                    'Access a development environment over SSH.'
                  )}
                  control={<SshHostsHeaderSlot />}
                />
                <SshPane addTargetIntentSignal={model.sshHostAddIntentSignal} />
              </div>
            </SshHostsHeaderSlotProvider>
          ) : null}
        </SettingsGroup>
      ) : null}
      {mounted && desktop ? (
        <SettingsGroup
          title={t('settings.remoteControl.inbound', 'Allow other devices to control this device')}
        >
          <RuntimeShareComputerSection
            isDefault={
              model.settings.activeRuntimeEnvironmentId == null &&
              model.runtimeEnvironments.some(isListedRemoteServer)
            }
          />
          <div id="mobile" data-settings-section="mobile" className="scroll-mt-8">
            <MobileSettingsPane hostScope={model.settingsHostScope} hostName={serverName} />
          </div>
        </SettingsGroup>
      ) : null}
    </SettingsSection>
  )
}

export function renderDeveloperPermissionsSettingsSection(
  context: SettingsRenderContext,
  t: Translate = translate
): React.JSX.Element | null {
  const { model, navigation, view } = context
  return model.showDesktopOnlySettings && model.isMac ? (
    <SettingsSection
      id="developer-permissions"
      title={t('auto.components.settings.Settings.65660d4548', 'macOS Permissions')}
      description={t(
        'auto.components.settings.Settings.9b83cc62c2',
        'macOS privacy access for terminal-launched developer tools.'
      )}
      searchEntries={navigation.getSectionSearchEntries('developer-permissions')}
    >
      {view.isSectionMounted('developer-permissions') ? <DeveloperPermissionsPane /> : null}
    </SettingsSection>
  ) : null
}
