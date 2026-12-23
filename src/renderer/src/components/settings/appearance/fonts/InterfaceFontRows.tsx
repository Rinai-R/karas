import type React from 'react'
import { useState } from 'react'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import {
  explicitAppFontFamily,
  resolveGlobalFontFamily
} from '../../../../../../shared/app-lifecycle/appearance/font-inheritance'
import { buildAppFontFamily } from '@/app-shell/appearance/app-font-family'
import { useTranslate } from '@/i18n/use-translate'
import type { AppearanceFontEntries } from './appearance-fonts-search'
import { FontPickerRow, FontPreview, type FontPickerSource } from './TypographyRows'

export function InterfaceFontRows({
  settings,
  updateSettings,
  entries,
  source,
  defaultLabel,
  forceVisible
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  entries: AppearanceFontEntries
  source: FontPickerSource
  defaultLabel: string
  forceVisible: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const [previewFont, setPreviewFont] = useState<string | null>(null)
  const saved = explicitAppFontFamily(settings)
  return (
    <>
      <FontPickerRow
        entry={entries.interface}
        forceVisible={forceVisible}
        value={saved}
        defaultLabel={defaultLabel}
        source={source}
        onPreview={setPreviewFont}
        onChange={(appFontFamily) => updateSettings({ appFontFamily })}
      />
      <FontPreview
        style={{
          fontFamily: buildAppFontFamily(
            (previewFont ?? saved) || resolveGlobalFontFamily(settings)
          )
        }}
      >
        <span className="flex flex-wrap gap-x-7 text-sm">
          <span>{t('settings.pages.appearance.previewSettings', 'Settings')}</span>
          <span>{t('settings.pages.appearance.previewAppearance', 'Appearance')}</span>
          <span>{t('settings.pages.appearance.previewShortcuts', 'Shortcuts')}</span>
        </span>
      </FontPreview>
    </>
  )
}
