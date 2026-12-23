import { Button } from '../../ui/button'
import { Slider } from '../../ui/slider'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { useTranslate } from '@/i18n/use-translate'

type ScrollSpeedRowProps = {
  label: string
  description?: string
  value: number
  defaultValue: number
  min: number
  max: number
  step: number
  onChange: (value: number) => void
}

export function ScrollSpeedRow({
  label,
  description,
  value,
  defaultValue,
  min,
  max,
  step,
  onChange
}: ScrollSpeedRowProps): React.JSX.Element {
  const t = useTranslate()
  return (
    <SettingsRow
      label={label}
      description={description}
      control={
        <div className="flex items-center gap-2.5">
          {value === defaultValue ? null : (
            <Button
              type="button"
              variant="ghost-muted"
              size="xs"
              onClick={() => onChange(defaultValue)}
            >
              {t('auto.components.settings.TerminalPane.scrollSpeed.reset', 'Reset')}
            </Button>
          )}
          <Slider
            className="w-36"
            min={min}
            max={max}
            step={step}
            value={[value]}
            thumbLabels={[label]}
            onValueChange={([next]) => {
              if (next !== undefined) {
                onChange(next)
              }
            }}
          />
          <span className="w-10 text-right font-mono text-xs tabular-nums text-muted-foreground">
            {Number(value.toFixed(2))}×
          </span>
        </div>
      }
    />
  )
}
