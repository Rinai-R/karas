import type React from 'react'
import { useTranslate } from '@/i18n/use-translate'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../../ui/select'
import { SettingsDisabledControlTooltip } from '../../form-controls/SettingsDisabledControlTooltip'
import { SettingsRow, SettingsSegmentedControl } from '../../form-controls/SettingsFormControls'
import type { SettingsSearchEntry } from '../../search/settings-search'
import { SearchableSetting } from '../../section-layout/SearchableSetting'
import { FontAutocomplete } from './FontAutocomplete'
import type { TypographyChoice } from './typography-choices'

export type FontPickerSource = {
  suggestions: string[]
  onRequestSuggestions?: () => void
}

type TypographyRowProps = {
  entry: SettingsSearchEntry
  /** The visible label when search needs a fuller title. */
  label?: string
  forceVisible: boolean
}

export function FontPickerRow({
  entry,
  label,
  forceVisible,
  description,
  value,
  defaultLabel,
  fallbackValue,
  source,
  disabledReason,
  action,
  onPreview,
  onChange
}: TypographyRowProps & {
  description?: string
  value: string
  /** Names what an empty value uses, and is the option that picks it. */
  defaultLabel?: string
  /** Saved in place of an empty value, for a font that has to name a family. */
  fallbackValue?: string
  source: FontPickerSource
  disabledReason?: string
  action?: React.ReactNode
  onPreview?: (font: string | null) => void
  onChange: (font: string) => void
}): React.JSX.Element {
  return (
    <SearchableSetting id={entry.targetSectionId} {...entry} forceVisible={forceVisible}>
      <SettingsRow
        label={label ?? entry.title}
        description={description}
        control={
          <div className="-me-3 flex flex-wrap items-center justify-end gap-2">
            {action}
            <SettingsDisabledControlTooltip reason={disabledReason}>
              <FontAutocomplete
                value={value}
                ariaLabel={label ?? entry.title}
                suggestions={source.suggestions}
                placeholder={defaultLabel ?? fallbackValue}
                defaultOptionLabel={defaultLabel}
                fallbackValue={fallbackValue}
                disabled={disabledReason !== undefined}
                commitMode="blur"
                onRequestSuggestions={source.onRequestSuggestions}
                onPreviewFontFamily={onPreview}
                onChange={onChange}
              />
            </SettingsDisabledControlTooltip>
          </div>
        }
      />
    </SearchableSetting>
  )
}

export function TypographySelectRow({
  entry,
  label,
  forceVisible,
  value,
  choices,
  disabledReason,
  onChange
}: TypographyRowProps & {
  value: number | null
  choices: readonly TypographyChoice[]
  disabledReason?: string
  onChange: (value: number | null) => void
}): React.JSX.Element {
  return (
    <SearchableSetting id={entry.targetSectionId} {...entry} forceVisible={forceVisible}>
      <SettingsRow
        label={label ?? entry.title}
        control={
          <SettingsDisabledControlTooltip reason={disabledReason}>
            <Select
              value={String(value)}
              disabled={disabledReason !== undefined}
              onValueChange={(next) => {
                const choice = choices.find((option) => String(option.value) === next)
                if (choice) {
                  onChange(choice.value)
                }
              }}
            >
              <SelectTrigger size="sm" surface="inline" aria-label={label ?? entry.title}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {choices.map((choice) => (
                  <SelectItem key={String(choice.value)} value={String(choice.value)}>
                    {choice.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </SettingsDisabledControlTooltip>
        }
      />
    </SearchableSetting>
  )
}

export function LigaturesRow({
  entry,
  label,
  forceVisible,
  value,
  onChange
}: TypographyRowProps & {
  value: 'auto' | 'on' | 'off'
  onChange: (value: 'auto' | 'on' | 'off') => void
}): React.JSX.Element {
  const t = useTranslate()
  return (
    <SearchableSetting id={entry.targetSectionId} {...entry} forceVisible={forceVisible}>
      <SettingsRow
        label={label ?? entry.title}
        control={
          <SettingsSegmentedControl
            ariaLabel={label ?? entry.title}
            value={value}
            onChange={onChange}
            options={[
              {
                value: 'auto',
                label: t('auto.components.settings.editorTypography.ligaturesAuto', 'Auto')
              },
              {
                value: 'on',
                label: t('auto.components.settings.editorTypography.ligaturesOn', 'On')
              },
              {
                value: 'off',
                label: t('auto.components.settings.editorTypography.ligaturesOff', 'Off')
              }
            ]}
          />
        }
      />
    </SearchableSetting>
  )
}

/** Sample text in the picked fonts; it repeats no information, so assistive tech skips it. */
export function FontPreview({
  className,
  style,
  children
}: {
  className?: string
  style?: React.CSSProperties
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <div
      aria-hidden="true"
      className={`my-3 rounded-lg px-3.5 py-3 wrap-anywhere ${className ?? 'bg-foreground/5 text-muted-foreground'}`}
      style={style}
    >
      {children}
    </div>
  )
}
