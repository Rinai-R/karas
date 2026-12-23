import type React from 'react'
import { useState } from 'react'
import { ChevronDown } from 'lucide-react'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import {
  DEFAULT_NATIVE_CHAT_CODE_FONT_SIZE,
  MAX_NATIVE_CHAT_CODE_FONT_SIZE,
  MAX_NATIVE_CHAT_FONT_SIZE,
  MAX_NATIVE_CHAT_LINE_HEIGHT,
  MIN_NATIVE_CHAT_CODE_FONT_SIZE,
  MIN_NATIVE_CHAT_FONT_SIZE,
  MIN_NATIVE_CHAT_LINE_HEIGHT,
  normalizeNativeChatAppearanceSettings,
  resolveNativeChatAppearanceSettings,
  resolveNativeChatFontSizes,
  type NativeChatAppearanceSettings
} from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { Button } from '@/components/ui/button'
import { Collapse } from '@/components/ui/collapse'
import { useTranslate } from '@/i18n/use-translate'
import { cn } from '@/lib/class-names'
import {
  NATIVE_CHAT_APPEARANCE_ROOT_CLASS,
  useNativeChatAppearanceStyle
} from '../../../native-chat/appearance/native-chat-appearance-style'
import { writeNativeChatAppearance } from '../../../native-chat/appearance/native-chat-appearance-write'
import { SettingsRow, SettingsSwitchRow } from '../../form-controls/SettingsFormControls'
import { SettingsDisabledControlTooltip } from '../../form-controls/SettingsDisabledControlTooltip'
import { SearchableSetting } from '../../section-layout/SearchableSetting'
import { useSettingsTargetReveal } from '../../section-layout/settings-target-highlight'
import { AppearancePercentSlider } from '../AppearancePercentSlider'
import type { AppearanceFontEntries } from './appearance-fonts-search'
import { FONT_CHEVRON_MOTION_CLASS } from './font-collapse-motion'
import {
  FontPickerRow,
  FontPreview,
  TypographySelectRow,
  type FontPickerSource
} from './TypographyRows'
import { lineHeightLabel, numberChoices, pixelLabel } from './typography-choices'

export function ChatFontRows({
  settings,
  updateSettings,
  entries,
  source,
  textDefaultLabel,
  codeDefaultLabel,
  followTerminalLabel,
  forceVisible,
  isSearching
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  entries: AppearanceFontEntries
  source: FontPickerSource
  textDefaultLabel: string
  codeDefaultLabel: string
  followTerminalLabel: string
  forceVisible: boolean
  isSearching: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const [previewText, setPreviewText] = useState<string | null>(null)
  const [previewCode, setPreviewCode] = useState<string | null>(null)
  const [codeSizeOpen, setCodeSizeOpen] = useState(false)
  const codeSizeRef = useSettingsTargetReveal<HTMLDivElement>(() => setCodeSizeOpen(true))
  const appearance = resolveNativeChatAppearanceSettings(settings.nativeChatAppearance)
  const matching = appearance.matchTerminalInterface
  const sizes = resolveNativeChatFontSizes(settings)
  const savedCodeSize =
    normalizeNativeChatAppearanceSettings(settings.nativeChatAppearance)?.codeFontSize ?? null
  const disabledReason = matching
    ? t(
        'settings.pages.appearance.terminalControlled',
        'Turn off Match terminal appearance to change this.'
      )
    : undefined
  const previewStyle = useNativeChatAppearanceStyle({
    ...settings,
    nativeChatAppearance: {
      ...settings.nativeChatAppearance,
      fontFamily: previewText ?? appearance.fontFamily,
      codeFontFamily: previewCode ?? appearance.codeFontFamily
    }
  })
  const update = (updates: NativeChatAppearanceSettings): void => {
    void writeNativeChatAppearance((current) => ({ ...current, ...updates }), updateSettings)
  }
  const formatPixels = (value: number): string => pixelLabel(value, t)
  const codeSizeExpanded = codeSizeOpen || isSearching

  return (
    <>
      <FontPickerRow
        entry={entries.chat}
        forceVisible={forceVisible}
        value={matching ? '' : appearance.fontFamily}
        defaultLabel={matching ? followTerminalLabel : textDefaultLabel}
        source={source}
        disabledReason={disabledReason}
        onPreview={setPreviewText}
        onChange={(fontFamily) => update({ fontFamily })}
      />
      <TypographySelectRow
        entry={entries.chatSize}
        forceVisible={forceVisible}
        value={sizes.fontSize}
        choices={numberChoices({
          min: MIN_NATIVE_CHAT_FONT_SIZE,
          max: MAX_NATIVE_CHAT_FONT_SIZE,
          current: sizes.fontSize,
          format: formatPixels
        })}
        disabledReason={disabledReason}
        onChange={(fontSize) => update({ fontSize: fontSize ?? undefined })}
      />
      <FontPickerRow
        entry={entries.code}
        forceVisible={forceVisible}
        value={matching ? '' : appearance.codeFontFamily}
        defaultLabel={matching ? followTerminalLabel : codeDefaultLabel}
        source={source}
        disabledReason={disabledReason}
        action={
          isSearching ? null : (
            <Button
              variant="ghost-muted"
              size="xs"
              aria-expanded={codeSizeOpen}
              onClick={() => setCodeSizeOpen(!codeSizeOpen)}
            >
              {codeSizeOpen
                ? t('settings.pages.appearance.hideCodeSize', 'Hide size')
                : savedCodeSize === null
                  ? t('settings.pages.appearance.adjustCodeSize', 'Adjust size')
                  : t('settings.pages.appearance.savedCodeSize', 'Size {{size}} px', {
                      size: savedCodeSize
                    })}
              <ChevronDown
                aria-hidden="true"
                className={cn(FONT_CHEVRON_MOTION_CLASS, codeSizeOpen && 'rotate-180')}
              />
            </Button>
          )
        }
        onPreview={setPreviewCode}
        onChange={(codeFontFamily) => update({ codeFontFamily })}
      />
      <div ref={codeSizeRef}>
        <Collapse open={codeSizeExpanded} keepMounted instant={isSearching}>
          <TypographySelectRow
            entry={entries.codeSize}
            forceVisible={forceVisible}
            value={matching ? sizes.codeFontSize : savedCodeSize}
            choices={[
              {
                value: null,
                label: t('settings.pages.appearance.autoCodeSize', 'Auto · text minus 1 px')
              },
              ...numberChoices({
                min: MIN_NATIVE_CHAT_CODE_FONT_SIZE,
                max: MAX_NATIVE_CHAT_CODE_FONT_SIZE,
                current: matching ? sizes.codeFontSize : savedCodeSize,
                format: formatPixels
                // Why: the store saves 12 as "unset", so picking it would land back on Auto.
              }).filter((choice) => matching || choice.value !== DEFAULT_NATIVE_CHAT_CODE_FONT_SIZE)
            ]}
            disabledReason={disabledReason}
            onChange={(codeFontSize) => update({ codeFontSize: codeFontSize ?? undefined })}
          />
        </Collapse>
      </div>
      <SearchableSetting
        id={entries.matchTerminal.targetSectionId}
        {...entries.matchTerminal}
        forceVisible={forceVisible}
      >
        <SettingsSwitchRow
          label={entries.matchTerminal.title}
          description={entries.matchTerminal.description}
          checked={matching}
          onChange={(matchTerminalInterface) => update({ matchTerminalInterface })}
        />
      </SearchableSetting>
      <TypographySelectRow
        entry={entries.chatLineHeight}
        forceVisible={forceVisible}
        value={appearance.lineHeight}
        choices={numberChoices({
          min: MIN_NATIVE_CHAT_LINE_HEIGHT,
          max: MAX_NATIVE_CHAT_LINE_HEIGHT,
          step: 0.1,
          current: appearance.lineHeight,
          format: lineHeightLabel
        })}
        onChange={(lineHeight) => update({ lineHeight: lineHeight ?? undefined })}
      />
      <SearchableSetting
        id={entries.chatContrast.targetSectionId}
        {...entries.chatContrast}
        forceVisible={forceVisible}
      >
        <SettingsRow
          label={entries.chatContrast.title}
          control={
            <SettingsDisabledControlTooltip reason={disabledReason}>
              <AppearancePercentSlider
                value={appearance.contrast}
                min={50}
                max={150}
                ariaLabel={entries.chatContrast.title}
                disabled={matching}
                onCommit={(contrast) => update({ contrast })}
              />
            </SettingsDisabledControlTooltip>
          }
        />
      </SearchableSetting>
      <FontPreview
        className={cn(
          NATIVE_CHAT_APPEARANCE_ROOT_CLASS,
          'space-y-1.5 text-chat-foreground',
          // Terminal colors need the terminal's canvas; app colors read on the page itself.
          matching ? 'border border-border' : 'bg-foreground/5'
        )}
        style={previewStyle}
      >
        <p className="text-sm leading-(--chat-prose-line-height)">
          {t('settings.pages.appearance.previewChat', 'Your changes are ready to review.')}
        </p>
        <pre className="font-mono text-chat-code leading-relaxed whitespace-pre-wrap">
          git diff --stat
        </pre>
      </FontPreview>
    </>
  )
}
