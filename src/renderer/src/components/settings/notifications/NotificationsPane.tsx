import { useEffect, useRef, useState } from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { SettingsRow, SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../search/settings-search'
import { Button } from '../../ui/button'
import { isMac } from '@/app-shell/chrome/app-window-chrome'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { useAppStore } from '@/store/index'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import {
  MacNotificationPermissionCard,
  useMacNotificationPermissionState
} from '@/components/notifications/mac-notification-permission-card'
import { NotificationHostToggles } from './NotificationHostToggles'
import { NotificationSoundSection } from './NotificationSoundSection'
import { PerfNoticeToggles } from './PerfNoticeToggles'
import { getNotificationsAdvancedSearchEntries } from './notifications-advanced-search'
import { sendNotificationSettingsTestNotification } from '@/components/notifications/notification-test-delivery'
import { useTranslate } from '@/i18n/use-translate'

type NotificationVolumeDraftState = {
  sourceVolume: number
  draft: number
}

function createNotificationVolumeDraftState(sourceVolume: number): NotificationVolumeDraftState {
  return {
    sourceVolume,
    draft: sourceVolume
  }
}

function resolveNotificationVolumeDraftState(
  state: NotificationVolumeDraftState,
  sourceVolume: number
): NotificationVolumeDraftState {
  return state.sourceVolume === sourceVolume
    ? state
    : createNotificationVolumeDraftState(sourceVolume)
}

type NotificationsPaneProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void | Promise<void>
}

export function NotificationsPane({
  settings,
  updateSettings
}: NotificationsPaneProps): React.JSX.Element {
  const t = useTranslate()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const notificationSettings = settings.notifications
  const notificationSettingsRef = useRef(notificationSettings)
  const [macPermissionState, setMacPermissionState] = useMacNotificationPermissionState(
    notificationSettings.enabled
  )

  const updateNotificationSettings = async (
    updates: Partial<GlobalSettings['notifications']>
  ): Promise<void> => {
    const nextNotifications = {
      ...notificationSettingsRef.current,
      ...updates
    }
    notificationSettingsRef.current = nextNotifications
    await updateSettings({
      notifications: {
        ...nextNotifications
      }
    })
  }

  useEffect(() => {
    notificationSettingsRef.current = notificationSettings
  }, [notificationSettings])

  const [volumeDraftState, setVolumeDraftState] = useState(() =>
    createNotificationVolumeDraftState(notificationSettings.customSoundVolume)
  )
  const resolvedVolumeDraftState = resolveNotificationVolumeDraftState(
    volumeDraftState,
    notificationSettings.customSoundVolume
  )
  if (resolvedVolumeDraftState !== volumeDraftState) {
    setVolumeDraftState(resolvedVolumeDraftState)
  }
  const volumeDraft = resolvedVolumeDraftState.draft
  const setVolumeDraft = (value: number): void => {
    setVolumeDraftState((current) => ({
      ...resolveNotificationVolumeDraftState(current, notificationSettings.customSoundVolume),
      draft: value
    }))
  }

  const handleVolumeCommit = (value: number): void => {
    if (notificationSettingsRef.current.customSoundVolume !== value) {
      void updateNotificationSettings({ customSoundVolume: value })
    }
  }

  const handleSendTestNotification = async (): Promise<void> => {
    useAppStore.getState().recordFeatureInteraction('notifications')
    const showsMacPermissionCard = macPermissionState !== null
    const outcome = await sendNotificationSettingsTestNotification(
      notificationSettings,
      volumeDraft,
      // Inline delivery state replaces ambiguous macOS banner-check toasts.
      showsMacPermissionCard ? { suppressSystemPermissionToasts: true } : undefined
    )
    if (!showsMacPermissionCard) {
      return
    }
    if (outcome === 'delivered') {
      setMacPermissionState('enabled')
    } else if (outcome === 'not-displayed') {
      setMacPermissionState('blocked')
    }
  }

  const enabled = notificationSettings.enabled
  const advancedMatches =
    normalizeSettingsSearchQuery(searchQuery) !== '' &&
    matchesSettingsSearch(searchQuery, getNotificationsAdvancedSearchEntries())

  return (
    <>
      {macPermissionState !== null ? (
        <MacNotificationPermissionCard state={macPermissionState} />
      ) : null}
      <SettingsGroup
        title={t('settings.pages.notifications.desktopGroup', 'Desktop notifications')}
      >
        <SettingsSwitchRow
          label={t('settings.pages.notifications.enabled', 'Allow desktop notifications')}
          description={t(
            'settings.pages.notifications.enabledDescription',
            'Get alerts from agents and the terminal.'
          )}
          checked={enabled}
          onChange={(next) => {
            if (next) {
              useAppStore.getState().recordFeatureInteraction('notifications')
            }
            void updateNotificationSettings({ enabled: next })
          }}
        />
        <SettingsSwitchRow
          label={t('settings.pages.notifications.agentNeedsInput', 'Agent needs input')}
          checked={notificationSettings.agentNeedsInput}
          disabled={!enabled}
          onChange={(agentNeedsInput) => void updateNotificationSettings({ agentNeedsInput })}
        />
        <SettingsSwitchRow
          label={t('settings.pages.notifications.agentTaskComplete', 'Agent finishes work')}
          checked={notificationSettings.agentTaskComplete}
          disabled={!enabled}
          onChange={(agentTaskComplete) => void updateNotificationSettings({ agentTaskComplete })}
        />
        <SettingsSwitchRow
          label={t('settings.pages.notifications.terminalBell', 'Terminal bell')}
          checked={notificationSettings.terminalBell}
          disabled={!enabled}
          onChange={(terminalBell) => void updateNotificationSettings({ terminalBell })}
        />
      </SettingsGroup>

      <SettingsGroup title={t('settings.pages.notifications.quietGroup', 'Do not disturb')}>
        <SettingsSwitchRow
          label={t('settings.pages.notifications.suppressWhenFocused', 'Mute while using Karas')}
          description={t(
            'settings.pages.notifications.suppressWhenFocusedDescription',
            'Skip notifications for the workspace you’re looking at.'
          )}
          checked={notificationSettings.suppressWhenFocused}
          disabled={!enabled}
          onChange={(suppressWhenFocused) =>
            void updateNotificationSettings({ suppressWhenFocused })
          }
        />
        {isMac && !isWebClientLocation() ? (
          <SettingsSwitchRow
            label={t('settings.pages.notifications.dockUnreadBadge', 'Show unread badge in Dock')}
            checked={notificationSettings.dockUnreadBadge}
            onChange={(dockUnreadBadge) => void updateNotificationSettings({ dockUnreadBadge })}
          />
        ) : null}
      </SettingsGroup>

      <SettingsGroup>
        <SettingsGroupDisclosure forceOpen={advancedMatches} flush>
          <NotificationSoundSection
            notificationSettings={notificationSettings}
            notificationsEnabled={enabled}
            volumeDraft={volumeDraft}
            onVolumeDraftChange={setVolumeDraft}
            onVolumeCommit={handleVolumeCommit}
            onUpdateNotificationSettings={updateNotificationSettings}
          />
          <SettingsRow
            label={t(
              'auto.components.settings.NotificationsPane.f5b0498e1f',
              'Send test notification'
            )}
            control={
              <Button
                variant="outline"
                size="sm"
                disabled={!enabled}
                onClick={() => void handleSendTestNotification()}
              >
                {t('settings.pages.notifications.sendTest', 'Send')}
              </Button>
            }
          />
          <NotificationHostToggles
            mutedNotificationSourceIds={notificationSettings.mutedNotificationSourceIds}
            disabled={!enabled}
            onChange={(hostIds, muted) =>
              void updateNotificationSettings({
                mutedNotificationSourceIds: muted
                  ? [
                      ...new Set([
                        ...notificationSettingsRef.current.mutedNotificationSourceIds,
                        ...hostIds
                      ])
                    ]
                  : notificationSettingsRef.current.mutedNotificationSourceIds.filter(
                      (id) => !hostIds.includes(id)
                    )
              })
            }
          />
          <SettingsSwitchRow
            label={t(
              'auto.components.settings.NotificationsPane.3b77513cd0',
              'Notify about hidden workspaces'
            )}
            description={t(
              'auto.components.settings.NotificationsPane.e4b5e909ff',
              "When off, workspaces hidden by a Hide switch in the sidebar's Filters menu show no unread dot and send no notifications to this computer or your phone."
            )}
            checked={notificationSettings.notifyHiddenWorkspaces}
            onChange={(notifyHiddenWorkspaces) =>
              void updateNotificationSettings({ notifyHiddenWorkspaces })
            }
          />
          <PerfNoticeToggles settings={settings} />
        </SettingsGroupDisclosure>
      </SettingsGroup>
    </>
  )
}
