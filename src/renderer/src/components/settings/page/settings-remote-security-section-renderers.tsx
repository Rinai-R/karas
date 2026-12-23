import { DeveloperPermissionsPane } from '../developer-permissions/DeveloperPermissionsPane'
import { PrivacyPane } from '../privacy/PrivacyPane'
import { RuntimeEnvironmentsPane } from '../runtime-environments/catalog/RuntimeEnvironmentsPane'
import { RuntimeServersPageProvider } from '../runtime-environments/runtime-servers-page-context'
import { SshPane } from '../ssh/SshPane'
import { SshHostsHeaderSlot, SshHostsHeaderSlotProvider } from '../ssh/ssh-hosts-header-slot'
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
      description={
        desktop
          ? t(
              'settings.remoteControl.description',
              'Connect to other devices or share access to this device.'
            )
          : t('auto.components.settings.Settings.7686cb5c36', 'Connect to a saved Karas server.')
      }
      searchEntries={navigation.getSectionSearchEntries('servers')}
      fullWidthDescriptionOnNarrow
    >
      {mounted ? (
        <div className="space-y-6">
          {desktop ? (
            <h3 className="text-lg font-semibold">
              {t('settings.remoteControl.outbound', 'Control other devices')}
            </h3>
          ) : null}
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
              <div id="ssh" data-settings-section="ssh" className="scroll-mt-8 space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <h4 className="text-sm font-semibold">
                    {t('auto.components.settings.Settings.045db77e21', 'SSH hosts')}
                  </h4>
                  <SshHostsHeaderSlot />
                </div>
                <SshPane addTargetIntentSignal={model.sshHostAddIntentSignal} />
              </div>
            </SshHostsHeaderSlotProvider>
          ) : null}
        </div>
      ) : null}
      {mounted && desktop ? (
        <div className="space-y-6 border-t border-border pt-6">
          <h3 className="text-lg font-semibold">
            {t('settings.remoteControl.inbound', 'Allow other devices to control this device')}
          </h3>
          <RuntimeShareComputerSection
            isDefault={
              model.settings.activeRuntimeEnvironmentId == null &&
              model.runtimeEnvironments.some(isListedRemoteServer)
            }
          />
          <div id="mobile" data-settings-section="mobile" className="scroll-mt-8 space-y-3">
            <div className="space-y-1">
              <h4 className="text-sm font-semibold">
                {t('auto.components.settings.Settings.c40dadaac8', 'Mobile')}{' '}
                <span className="text-2xs font-normal text-muted-foreground">
                  {t('auto.hooks.useSettingsNavigationMetadata.40d80bad8a', 'Beta')}
                </span>
              </h4>
              <p className="text-sm text-muted-foreground">
                {serverName === null
                  ? t(
                      'auto.components.settings.Settings.c6c01ac209',
                      'Control terminals and agents from your phone.'
                    )
                  : t(
                      'components.settings.mobile.remoteHostDescription',
                      'Control terminals and agents on {{host}} from your phone.',
                      { host: serverName }
                    )}
              </p>
            </div>
            <MobileSettingsPane hostScope={model.settingsHostScope} />
          </div>
        </div>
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

export function renderPrivacySettingsSection(
  context: SettingsRenderContext,
  t: Translate = translate
): React.JSX.Element {
  const { model, navigation, view } = context
  return (
    <SettingsSection
      id="privacy"
      title={t('auto.components.settings.Settings.742ca66ea6', 'Privacy & telemetry')}
      description={t(
        'auto.components.settings.Settings.c1b43dc4e2',
        'Anonymous usage data and telemetry controls.'
      )}
      searchEntries={navigation.getSectionSearchEntries('privacy')}
    >
      {view.isSectionMounted('privacy') ? <PrivacyPane settings={model.settings} /> : null}
    </SettingsSection>
  )
}
