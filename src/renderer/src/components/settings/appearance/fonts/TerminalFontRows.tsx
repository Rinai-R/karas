import type React from 'react'
import { useState } from 'react'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import { buildFontFamily } from '../../../../../../shared/styles/monospace-font-family'
import {
  resolveTerminalFontWeights,
  TERMINAL_FONT_WEIGHT_MAX,
  TERMINAL_FONT_WEIGHT_MIN,
  TERMINAL_FONT_WEIGHT_STEP
} from '../../../../../../shared/terminal/appearance/terminal-fonts'
import { resolveTerminalLigaturesEnabled } from '../../../../../../shared/terminal/appearance/terminal-ligatures'
import {
  MAX_TERMINAL_LINE_HEIGHT,
  MIN_TERMINAL_LINE_HEIGHT,
  normalizeTerminalLineHeight
} from '../../../../../../shared/terminal/appearance/terminal-line-height-settings'
import { useTranslate } from '@/i18n/use-translate'
import { EDITOR_TYPOGRAPHY_SURFACE_CLASS } from '@/lib/editor/appearance/editor-typography'
import type { AppearanceFontEntries } from './appearance-fonts-search'
import {
  FontPickerRow,
  FontPreview,
  LigaturesRow,
  TypographySelectRow,
  type FontPickerSource
} from './TypographyRows'
import { lineHeightLabel, numberChoices, pixelLabel } from './typography-choices'

const MIN_TERMINAL_FONT_SIZE = 10
const MAX_TERMINAL_FONT_SIZE = 24

export function TerminalFontRows({
  settings,
  updateSettings,
  entries,
  source,
  defaultFont,
  forceVisible
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  entries: AppearanceFontEntries
  source: FontPickerSource
  defaultFont: string
  forceVisible: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const [previewFont, setPreviewFont] = useState<string | null>(null)
  const font = previewFont ?? settings.terminalFontFamily
  const { fontWeight, fontWeightBold } = resolveTerminalFontWeights(
    settings.terminalFontWeight,
    settings.terminalFontWeightBold
  )
  const lineHeight = normalizeTerminalLineHeight(settings.terminalLineHeight)
  const ligatures = resolveTerminalLigaturesEnabled(settings.terminalLigatures, font)
  const weightChoices = (current: number) =>
    numberChoices({
      min: TERMINAL_FONT_WEIGHT_MIN,
      max: TERMINAL_FONT_WEIGHT_MAX,
      step: TERMINAL_FONT_WEIGHT_STEP,
      current,
      format: String
    })
  return (
    <>
      <FontPickerRow
        entry={entries.terminal}
        forceVisible={forceVisible}
        value={settings.terminalFontFamily}
        fallbackValue={defaultFont}
        source={source}
        onPreview={setPreviewFont}
        onChange={(terminalFontFamily) => updateSettings({ terminalFontFamily })}
      />
      <TypographySelectRow
        entry={entries.terminalSize}
        forceVisible={forceVisible}
        value={settings.terminalFontSize}
        choices={numberChoices({
          min: MIN_TERMINAL_FONT_SIZE,
          max: MAX_TERMINAL_FONT_SIZE,
          current: settings.terminalFontSize,
          format: (value) => pixelLabel(value, t)
        })}
        onChange={(size) => size !== null && updateSettings({ terminalFontSize: size })}
      />
      <TypographySelectRow
        entry={entries.terminalWeight}
        forceVisible={forceVisible}
        value={fontWeight}
        choices={weightChoices(fontWeight)}
        onChange={(weight) => weight !== null && updateSettings({ terminalFontWeight: weight })}
      />
      <TypographySelectRow
        entry={entries.terminalBoldWeight}
        forceVisible={forceVisible}
        value={fontWeightBold}
        choices={weightChoices(fontWeightBold)}
        onChange={(weight) => weight !== null && updateSettings({ terminalFontWeightBold: weight })}
      />
      <TypographySelectRow
        entry={entries.terminalLineHeight}
        forceVisible={forceVisible}
        value={lineHeight}
        choices={numberChoices({
          min: MIN_TERMINAL_LINE_HEIGHT,
          max: MAX_TERMINAL_LINE_HEIGHT,
          step: 0.1,
          current: lineHeight,
          format: lineHeightLabel
        })}
        onChange={(next) => next !== null && updateSettings({ terminalLineHeight: next })}
      />
      <LigaturesRow
        entry={entries.terminalLigatures}
        forceVisible={forceVisible}
        value={settings.terminalLigatures ?? 'auto'}
        onChange={(terminalLigatures) => updateSettings({ terminalLigatures })}
      />
      <FontPreview
        className={`${EDITOR_TYPOGRAPHY_SURFACE_CLASS} bg-foreground/5 text-muted-foreground`}
        style={{
          fontFamily: buildFontFamily(font || defaultFont),
          fontSize: settings.terminalFontSize,
          fontWeight,
          lineHeight,
          fontVariantLigatures: ligatures ? 'normal' : 'none'
        }}
      >
        <div>
          <b style={{ fontWeight: fontWeightBold }}>~/karas</b>
          {' $ echo 42'}
        </div>
        <div>42</div>
      </FontPreview>
    </>
  )
}
