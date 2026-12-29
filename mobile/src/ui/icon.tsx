import { memo } from 'react'
import { SvgAst, parse, type JsxAST } from 'react-native-svg'
import { useTheme } from '../theme'
import { LUCIDE } from './lucide'

export type IconName = keyof typeof LUCIDE

const parsed = new Map<string, JsxAST | null>()

/** A drawing given as the inside of an SVG with a view box of 24. */
export const Drawing = memo(function Drawing({
  inside,
  size,
  color,
  attributes
}: {
  inside: string
  size: number
  color: string
  attributes: string
}) {
  const key = attributes + inside
  let ast = parsed.get(key)
  if (ast === undefined) {
    ast = parse(`<svg viewBox="0 0 24 24" ${attributes}>${inside}</svg>`)
    parsed.set(key, ast)
  }
  return <SvgAst ast={ast} override={{ width: size, height: size, color }} />
})

export function Icon({
  name,
  size = 20,
  color,
  weight = 1.75
}: {
  name: IconName
  size?: number
  color?: string
  weight?: number
}) {
  const theme = useTheme()
  return (
    <Drawing
      inside={LUCIDE[name]}
      size={size}
      color={color ?? theme.textPrimary}
      attributes={`fill="none" stroke="currentColor" stroke-width="${weight}" stroke-linecap="round" stroke-linejoin="round"`}
    />
  )
}
