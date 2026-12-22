import { useId } from 'react'
import type { TriggerConfigField } from '../../../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { TriggerPatch } from '../../../../../shared/automations/trigger-management'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue
} from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { TriggerDurationField } from './TriggerDurationField'
import { useTriggerCopy } from './trigger-copy'
import { pluginFieldIssue } from './trigger-draft'

type FieldValue = NonNullable<TriggerPatch['pluginConfig']>[string] | null

export function TriggerPluginField({
  field,
  value,
  disabled,
  onChange
}: {
  field: TriggerConfigField
  value: FieldValue | undefined
  disabled: boolean
  onChange: (value: FieldValue) => void
}): React.JSX.Element {
  const id = useId()
  const copy = useTriggerCopy()
  const { type, key, label, required, validation, options, placeholder } = field
  const issue = pluginFieldIssue(field, value)
  const props = { id, 'data-testid': `trigger-plugin-${key}`, 'aria-invalid': !!issue, disabled }
  const caption = (
    <Label htmlFor={id} variant="dialog-field">
      {label}
    </Label>
  )
  const control = (): React.ReactNode => {
    switch (type) {
      case 'duration':
        return (
          <TriggerDurationField
            field={`plugin-${key}`}
            label={label}
            disabled={disabled}
            value={String(value ?? '')}
            minimum={validation?.min}
            maximum={validation?.max}
            required={!!required}
            invalid={!!issue}
            onChange={(next) => onChange(next === '' ? null : Number(next))}
          />
        )
      case 'boolean':
        return (
          <div className="flex items-center justify-between gap-3">
            {caption}
            <Switch {...props} checked={value === true} onCheckedChange={onChange} />
          </div>
        )
      case 'select':
        return (
          <>
            {caption}
            <Select
              disabled={disabled}
              value={typeof value === 'string' ? `value:${value}` : ''}
              onValueChange={(next) => onChange(next === 'none' ? null : next.slice(6))}
            >
              <SelectTrigger {...props} size="sm" className="w-full min-w-0">
                <SelectValue placeholder={placeholder || copy.choose} />
              </SelectTrigger>
              <SelectContent>
                {!required && field.defaultValue === undefined && (
                  <SelectItem value="none">{copy.none}</SelectItem>
                )}
                {options?.map((option) => (
                  <SelectItem key={option.value} value={`value:${option.value}`}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </>
        )
      case 'multiselect': {
        const selected = Array.isArray(value) ? value : []
        return (
          <fieldset {...props} className="min-w-0 space-y-1.5">
            <legend className="text-[13px] font-medium">{label}</legend>
            <div className="flex flex-wrap gap-x-3 gap-y-2">
              {options?.map((option) => (
                <label
                  key={option.value}
                  className="flex min-w-0 items-center gap-1.5 text-xs wrap-anywhere"
                >
                  <Checkbox
                    checked={selected.includes(option.value)}
                    disabled={disabled}
                    onCheckedChange={(checked) =>
                      onChange(
                        checked
                          ? [...selected, option.value]
                          : selected.filter((item) => item !== option.value)
                      )
                    }
                  />
                  {option.label}
                </label>
              ))}
            </div>
          </fieldset>
        )
      }
      case 'string':
      case 'url':
      case 'number':
      case 'repo':
      case 'secretRef':
        return (
          <>
            {caption}
            <Input
              {...props}
              variant={type === 'string' ? 'default' : 'code'}
              className="h-8"
              required={required}
              type={type === 'number' ? 'number' : type === 'url' ? 'url' : 'text'}
              placeholder={placeholder}
              min={validation?.min}
              max={validation?.max}
              step={type === 'number' ? 'any' : undefined}
              minLength={validation?.minLength}
              maxLength={validation?.maxLength ?? 4096}
              autoComplete="off"
              spellCheck={false}
              value={String(value ?? '')}
              onChange={(event) => {
                const next = event.target.value
                onChange(next === '' ? null : type === 'number' ? Number(next) : next)
              }}
            />
          </>
        )
    }
  }
  return (
    <div className="col-span-full min-w-0 space-y-1.5 wrap-anywhere">
      {control()}
      {field.description && <p className="text-xs text-muted-foreground">{field.description}</p>}
      {type === 'secretRef' && <p className="text-xs text-muted-foreground">{copy.secretHint}</p>}
      {issue && <p className="text-xs text-destructive">{copy[issue].replace('{label}', label)}</p>}
    </div>
  )
}
