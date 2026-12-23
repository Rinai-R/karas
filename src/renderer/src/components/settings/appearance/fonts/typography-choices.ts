import type { Translate } from '@/i18n/use-translate'

/** `null` follows another font setting or the renderer's own choice. */
export type TypographyChoice = { value: number | null; label: string }

/** Every step in the range, plus a saved value that sits between steps or outside it. */
export function numberChoices({
  min,
  max,
  step = 1,
  current,
  format
}: {
  min: number
  max: number
  step?: number
  current: number | null
  format: (value: number) => string
}): TypographyChoice[] {
  const values = Array.from({ length: Math.round((max - min) / step) + 1 }, (_, index) =>
    Number((min + index * step).toFixed(2))
  )
  if (current !== null && !values.includes(current)) {
    values.push(current)
    values.sort((left, right) => left - right)
  }
  return values.map((value) => ({ value, label: format(value) }))
}

export function pixelLabel(value: number, t: Translate): string {
  return `${value} ${t('settings.appearance.chat.pixels', 'px')}`
}

export function lineHeightLabel(value: number): string {
  return `${Number.isInteger(value) ? value.toFixed(1) : value} ×`
}
