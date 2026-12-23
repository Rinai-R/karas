import type React from 'react'
import { useState } from 'react'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import {
  EDITOR_FONT_SIZE_MAX,
  EDITOR_FONT_SIZE_MIN,
  EDITOR_LINE_HEIGHT_MAX,
  EDITOR_LINE_HEIGHT_MIN,
  EDITOR_REGULAR_FONT_WEIGHT,
  resolveEditorLigaturesMode,
  resolveEditorTypography
} from '../../../../../../shared/editor/editor-typography'
import {
  normalizeFontWeight,
  TERMINAL_FONT_WEIGHT_MAX,
  TERMINAL_FONT_WEIGHT_MIN,
  TERMINAL_FONT_WEIGHT_STEP
} from '../../../../../../shared/terminal/appearance/terminal-fonts'
import { isMacUserAgent } from '@/app-shell/platform/user-agent-platform'
import { useTranslate } from '@/i18n/use-translate'
import {
  EDITOR_TYPOGRAPHY_SURFACE_CLASS,
  editorTypographyTextStyle
} from '@/lib/editor/appearance/editor-typography'
import type { CodeFontSmoothing } from '@/lib/editor/appearance/code-font-smoothing'
import { SettingsRow, SettingsSegmentedControl } from '../../form-controls/SettingsFormControls'
import { SearchableSetting } from '../../section-layout/SearchableSetting'
import type { AppearanceFontEntries } from './appearance-fonts-search'
import {
  FontPickerRow,
  FontPreview,
  LigaturesRow,
  TypographySelectRow,
  type FontPickerSource
} from './TypographyRows'
import { lineHeightLabel, numberChoices, pixelLabel } from './typography-choices'

// Monaco reads a line height of 8 or more as pixels.
const PIXEL_LINE_HEIGHT = 8

export function EditorFontRows({
  settings,
  updateSettings,
  entries,
  source,
  followTerminalLabel,
  forceVisible
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  entries: AppearanceFontEntries
  source: FontPickerSource
  followTerminalLabel: string
  forceVisible: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const [previewFont, setPreviewFont] = useState<string | null>(null)
  const size = settings.editorFontSize || null
  const weight = normalizeFontWeight(settings.editorFontWeight, EDITOR_REGULAR_FONT_WEIGHT)
  const lineHeight = settings.editorLineHeight || null
  const typography = resolveEditorTypography(
    { ...settings, editorFontFamily: previewFont ?? settings.editorFontFamily },
    0
  )
  const smoothingLabel = t('settings.pages.appearance.codeSmoothing', 'Code font smoothing')
  return (
    <>
      <FontPickerRow
        entry={entries.editor}
        forceVisible={forceVisible}
        value={settings.editorFontFamily ?? ''}
        defaultLabel={followTerminalLabel}
        source={source}
        onPreview={setPreviewFont}
        onChange={(editorFontFamily) => updateSettings({ editorFontFamily })}
      />
      <TypographySelectRow
        entry={entries.editorSize}
        label={t('settings.pages.appearance.editorSize', 'Editor size')}
        forceVisible={forceVisible}
        value={size}
        choices={[
          {
            value: null,
            label: t('settings.pages.appearance.useTerminalSize', 'Use terminal size')
          },
          ...numberChoices({
            min: EDITOR_FONT_SIZE_MIN,
            max: EDITOR_FONT_SIZE_MAX,
            current: size,
            format: (value) => pixelLabel(value, t)
          })
        ]}
        onChange={(next) => updateSettings({ editorFontSize: next ?? undefined })}
      />
      <TypographySelectRow
        entry={entries.editorWeight}
        label={t('settings.pages.appearance.editorWeight', 'Font weight')}
        forceVisible={forceVisible}
        value={weight}
        choices={numberChoices({
          min: TERMINAL_FONT_WEIGHT_MIN,
          max: TERMINAL_FONT_WEIGHT_MAX,
          step: TERMINAL_FONT_WEIGHT_STEP,
          current: weight,
          format: String
        })}
        onChange={(next) => updateSettings({ editorFontWeight: next ?? undefined })}
      />
      <TypographySelectRow
        entry={entries.editorLineHeight}
        label={t('auto.components.settings.TerminalAppearanceSection.d9c0df9673', 'Line height')}
        forceVisible={forceVisible}
        value={lineHeight}
        choices={[
          {
            value: null,
            label: t('auto.components.settings.editorTypography.lineHeightAuto', 'Auto')
          },
          ...numberChoices({
            min: EDITOR_LINE_HEIGHT_MIN,
            max: EDITOR_LINE_HEIGHT_MAX,
            step: 0.1,
            current: lineHeight,
            format: (value) =>
              value >= PIXEL_LINE_HEIGHT ? pixelLabel(value, t) : lineHeightLabel(value)
          })
        ]}
        onChange={(next) => updateSettings({ editorLineHeight: next ?? undefined })}
      />
      <LigaturesRow
        entry={entries.editorLigatures}
        label={t('auto.components.settings.TerminalAppearanceSection.e4cccb139e', 'Font ligatures')}
        forceVisible={forceVisible}
        value={resolveEditorLigaturesMode(settings)}
        onChange={(editorLigatures) => updateSettings({ editorLigatures })}
      />
      {isMacUserAgent() ? (
        <SearchableSetting
          id={entries.smoothing.targetSectionId}
          {...entries.smoothing}
          forceVisible={forceVisible}
        >
          <SettingsRow
            label={smoothingLabel}
            control={
              <SettingsSegmentedControl<CodeFontSmoothing>
                ariaLabel={smoothingLabel}
                value={settings.codeFontSmoothing === 'native' ? 'native' : 'grayscale'}
                onChange={(codeFontSmoothing) => updateSettings({ codeFontSmoothing })}
                options={[
                  {
                    value: 'grayscale',
                    label: t(
                      'auto.components.settings.editorTypography.fontSmoothingGrayscale',
                      'Grayscale'
                    )
                  },
                  {
                    value: 'native',
                    label: t(
                      'auto.components.settings.editorTypography.fontSmoothingNative',
                      'Native'
                    )
                  }
                ]}
              />
            }
          />
        </SearchableSetting>
      ) : null}
      <FontPreview
        className={`${EDITOR_TYPOGRAPHY_SURFACE_CLASS} bg-foreground/5 text-muted-foreground`}
        style={editorTypographyTextStyle(typography)}
      >
        <div>{'const valid = n => n >= 0'}</div>
        <div>valid(42) // true</div>
      </FontPreview>
    </>
  )
}
