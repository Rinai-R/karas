import { useId, useState } from 'react'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue
} from '@/components/ui/select'
import { formatMinutesDuration, uiNumberFormat } from '@/i18n/ui-intl-formatters'
import { useTriggerCopy } from './trigger-copy'

const SECOND_FORMAT: Intl.NumberFormatOptions = {
  style: 'unit',
  unit: 'second',
  unitDisplay: 'long'
}

export function formatTriggerDuration(ms: number, locale: string): string {
  return ms > 0 && ms % 60_000 === 0
    ? formatMinutesDuration(ms / 60_000, locale)
    : uiNumberFormat(SECOND_FORMAT, locale).format(ms / 1000)
}

const LIMITS = {
  intervalMs: { min: 1000, max: 2_147_483_647 },
  graceMs: { min: 0, max: 2_147_483_647 },
  budgetMs: { min: 1000, max: 2_147_483_647 },
  debounceMs: { min: 0, max: 60_000 },
  maxWaitMs: { min: 1, max: 300_000 }
}
export type DurationField = keyof typeof LIMITS

function isBuiltinDuration(field: string): field is DurationField {
  return Object.hasOwn(LIMITS, field)
}

// Each unit keeps enough decimal places to recover every integer millisecond on input.
const UNITS = {
  second: { factor: 1000, digits: 3 },
  minute: { factor: 60_000, digits: 5 },
  hour: { factor: 3_600_000, digits: 7 }
}
type Unit = keyof typeof UNITS

function preferredUnit(ms: number): Unit {
  if (ms > 0 && ms % UNITS.hour.factor === 0) {
    return 'hour'
  }
  return ms > 0 && ms % UNITS.minute.factor === 0 ? 'minute' : 'second'
}

export function TriggerDurationField({
  field,
  label,
  value,
  onChange,
  disabled,
  minimum,
  maximum,
  required = true,
  invalid = false
}: {
  field: DurationField | `plugin-${string}`
  label: string
  value: string
  onChange: (value: string) => void
  disabled: boolean
  minimum?: number
  maximum?: number
  required?: boolean
  invalid?: boolean
}): React.JSX.Element {
  const copy = useTriggerCopy()
  const id = useId()
  const [unit, setUnit] = useState(() => preferredUnit(Number(value)))
  const [editing, setEditing] = useState<string | null>(null)
  const { factor, digits } = UNITS[unit]
  const bounds = isBuiltinDuration(field) ? LIMITS[field] : { min: 0, max: 2_147_483_647 }
  const display = (ms: number): string => (ms / factor).toFixed(digits).replace(/\.?0+$/, '')
  const toDraft = (amount: string): string =>
    amount === '' ? '' : String(Math.round(Number(amount) * factor))
  // Keep incomplete decimals while typing. Switching units never writes to the draft.
  const amount =
    editing !== null && toDraft(editing) === value ? editing : value && display(Number(value))
  return (
    <div className="min-w-0 space-y-1.5">
      <Label variant="dialog-field" htmlFor={id}>
        {label}
      </Label>
      <div className="karas-trigger-duration flex min-w-0 items-center rounded-md border border-border pl-2 focus-within:ring-2 focus-within:ring-ring/50">
        <Input
          id={id}
          data-testid={`trigger-${field}`}
          type="number"
          surface="embedded"
          className="h-7 min-w-0 flex-1"
          min={display(minimum ?? bounds.min)}
          max={display(maximum ?? bounds.max)}
          step="any"
          required={required}
          aria-invalid={invalid || undefined}
          value={amount}
          onChange={(event) => {
            const next = event.target.value
            setEditing(next)
            onChange(toDraft(next))
          }}
          onBlur={() => setEditing(null)}
        />
        <Select
          disabled={disabled}
          value={unit}
          onValueChange={(next) => {
            if (next === 'minute' || next === 'hour' || next === 'second') {
              setUnit(next)
            }
          }}
        >
          <SelectTrigger
            data-testid={`trigger-${field}-unit`}
            aria-label={`${label} · ${copy.configUnit}`}
            size="sm"
            density="compact"
            surface="inline"
            className="shrink-0"
          >
            <SelectValue>
              {unit === 'hour'
                ? copy.unitHour
                : unit === 'minute'
                  ? copy.unitMinute
                  : copy.unitSecond}
            </SelectValue>
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="second">{copy.configSeconds}</SelectItem>
            <SelectItem value="minute">{copy.configMinutes}</SelectItem>
            <SelectItem value="hour">{copy.configHours}</SelectItem>
          </SelectContent>
        </Select>
      </div>
    </div>
  )
}
