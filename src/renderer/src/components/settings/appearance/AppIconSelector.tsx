import type React from 'react'
import {
  CUSTOM_APP_ICON_ID,
  type AppIconId
} from '../../../../../shared/app-lifecycle/identity/app-icon'
import { Button } from '../../ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '../../ui/tooltip'
import { useTranslate } from '@/i18n/use-translate'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { APP_ICON_URLS } from './app-icon-urls'
import { getAppIconEntry, getCustomAppIconEntry } from './appearance-app-icon-search'
import type { AppIconChoice } from './use-app-icon-choice'

export function AppIconSetting({
  choice,
  forceVisible
}: {
  choice: AppIconChoice
  forceVisible?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const entry = getAppIconEntry()
  const names: Record<AppIconId, string> = {
    classic: t('settings.appearance.appIcon.classicName', 'Charcoal Silver'),
    white: t('settings.appearance.appIcon.whiteName', 'Ink White'),
    watercolor: t('settings.pages.appearance.iconTitanium', 'Titanium'),
    sunset: t('settings.pages.appearance.iconIndigo', 'Indigo'),
    custom: t('settings.appearance.appIcon.customName', 'Custom')
  }
  return (
    <SearchableSetting id={entry.targetSectionId} {...entry} forceVisible={forceVisible}>
      <SettingsRow
        label={t('settings.pages.appearance.appIcon', 'App icon')}
        description={names[choice.selected]}
        control={
          <div className="flex flex-wrap items-center justify-end gap-2">
            {choice.options.map((icon) => (
              <Tooltip key={icon}>
                <TooltipTrigger asChild>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-preview"
                    aria-label={names[icon]}
                    aria-pressed={choice.selected === icon}
                    onClick={() => choice.select(icon)}
                  >
                    <img
                      src={
                        icon === CUSTOM_APP_ICON_ID
                          ? (choice.customPreviewUrl ?? undefined)
                          : APP_ICON_URLS[icon]
                      }
                      alt=""
                      className="size-9 rounded-[9px] object-contain"
                    />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>{names[icon]}</TooltipContent>
              </Tooltip>
            ))}
          </div>
        }
      />
    </SearchableSetting>
  )
}

export function CustomAppIconSetting({ choice }: { choice: AppIconChoice }): React.JSX.Element {
  const t = useTranslate()
  const entry = getCustomAppIconEntry()
  return (
    <SearchableSetting id={entry.targetSectionId} {...entry}>
      <SettingsRow
        label={t('settings.pages.appearance.customAppIcon', 'Custom app icon')}
        control={
          <div className="flex flex-wrap items-center justify-end gap-2">
            {choice.customPreviewUrl ? (
              <Button
                variant="ghost-muted-destructive"
                size="sm"
                onClick={() => void choice.removeCustom()}
              >
                {t('settings.appearance.appIcon.removeCustom', 'Remove custom icon')}
              </Button>
            ) : null}
            <Button variant="secondary" size="sm" onClick={() => void choice.importCustom()}>
              {choice.customPreviewUrl
                ? t('settings.appearance.appIcon.replaceCustom', 'Replace custom icon…')
                : t('settings.appearance.appIcon.importCustom', 'Custom…')}
            </Button>
          </div>
        }
      />
    </SearchableSetting>
  )
}
