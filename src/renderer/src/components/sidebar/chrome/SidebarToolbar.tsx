import React from 'react'
import { useUiLanguageRevision } from '@/i18n/use-ui-language-revision'
import { SidebarSettingsHelpMenu, useSetupMilestones } from './SidebarSettingsHelpMenu'
import { useHelpMenuController } from './help-menu-controller'
import { AppRailAccountMenu } from '../../app-rail/AppRailAccountMenu'
import { getHostSettingOverride } from '../../../../../shared/execution-host/host-setting-overrides'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../../shared/execution-host/execution-host'
import { appStoreActions } from '@/store/actions'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreKey } from '@/store/use-app-store-keys'

const SidebarToolbar = React.memo(function SidebarToolbar() {
  // Subscribe across this memo boundary so asynchronously applied locale changes relabel the toolbar and its children.
  useUiLanguageRevision()
  return (
    <div className="mx-4 mt-auto flex shrink-0 items-center gap-1 border-t border-worktree-sidebar-border pt-2.5 pb-3.5 text-worktree-sidebar-foreground">
      <SidebarDeviceMenu />
      <SidebarSettingsHelpMenu />
    </div>
  )
})

function SidebarDeviceMenu(): React.JSX.Element {
  const t = useTranslate()
  const deviceName =
    useAppStoreKey('settings', (settings) =>
      getHostSettingOverride(settings, LOCAL_EXECUTION_HOST_ID, 'displayLabel')
    ) ?? t('components.settings.hostScope.thisComputer', 'This computer')
  const milestones = useSetupMilestones()
  const help = useHelpMenuController(null, 'grouped')
  return (
    <>
      <AppRailAccountMenu
        deviceName={deviceName}
        help={help}
        milestones={milestones}
        settingsActive={false}
        onOpenSettings={appStoreActions.openSettingsPage}
        tabStop
      />
      {help.dialog}
    </>
  )
}

export default SidebarToolbar
