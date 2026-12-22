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
  minimum
}: {
  field: DurationField
  label: string
  value: string
  onChange: (value: string) => void
  disabled: boolean
  minimum?: number
}): React.JSX.Element {
  const copy = useTriggerCopy()
  const id = useId()
  const [unit, setUnit] = useState(() => preferredUnit(Number(value)))
  const [editing, setEditing] = useState<string | null>(null)
  const { factor, digits } = UNITS[unit]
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
      <div className="flex min-w-0 gap-1.5">
        <Input
          id={id}
          data-testid={`trigger-${field}`}
          type="number"
          className="h-8 flex-1"
          min={display(minimum ?? LIMITS[field].min)}
          max={display(LIMITS[field].max)}
          step="any"
          required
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
            className="w-28 shrink-0"
          >
            <SelectValue />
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
