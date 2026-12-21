import { expect, it } from 'vitest'
import { isSafeOpenUiProgram } from './openui-program'

it('allows partial forward references and arbitrary punctuation only in quoted content', () => {
  const program =
    'root = Card("进度", [summary, chart])\nsummary = Text("\\"Query(@a)\\" <script> = ")\nchart = BarChart("Change", ["A"], [-1.5])'
  expect(isSafeOpenUiProgram(program, false)).toBe(true)
  const partial = program.slice(0, program.indexOf('<script>'))
  expect(isSafeOpenUiProgram(partial, true)).toBe(true)
  expect(isSafeOpenUiProgram(partial, false)).toBe(false)
  expect(isSafeOpenUiProgram('root = Card("OK", [next])', true)).toBe(true)
  expect(isSafeOpenUiProgram('root = Card("OK", [next])', false)).toBe(false)
})

it.each([
  'Query("lookup")',
  'Mutation("write")',
  '@http("read")',
  'Text($value)',
  'Button("OK", {action: "OpenUrl"})',
  'Text(1 + 2)',
  'Button("OK")\n<script>',
  'Text(1e999)',
  'Text(constructor)',
  'Text(__proto__)',
  'Text(prototype)',
  'Text("one")\na = Text("two")',
  'a',
  'b\nb = a',
  'Text("x")]\nroot = Card("y", [])'
])(
  'rejects unsafe calls and ambiguous declarations in previews and settled cards (%s)',
  (value) => {
    const program = `root = Card("Title", [a])\na = ${value}`
    expect(isSafeOpenUiProgram(program, true)).toBe(false)
    expect(isSafeOpenUiProgram(program, false)).toBe(false)
  }
)

it('bounds UTF-8 bytes, alias chains, nesting and expanded component counts before parsing', () => {
  const repeated = (count: number) =>
    `root = Card("Report", [${Array(count).fill('a').join(',')}])\na = Text("OK")`
  expect(isSafeOpenUiProgram(repeated(255), false)).toBe(true)
  expect(isSafeOpenUiProgram(repeated(256), false)).toBe(false)
  const alias = Array.from({ length: 16 }, (_, i) => `x${i + 1} = x${i}`).join('\n')
  const oversized = [
    `root = Card("${'字'.repeat(22000)}", [])`,
    `root = Card("", [x16])\nx0 = Text("ok")\n${alias}`,
    `root = Card("", ${'['.repeat(12)}${']'.repeat(12)})`,
    `root = Card("", [a,a,a])\na = Grid(2, [${Array(90).fill('b').join(',')}])\nb = Text("OK")`
  ]
  for (const source of oversized) {
    expect(isSafeOpenUiProgram(source, true)).toBe(false)
    expect(isSafeOpenUiProgram(source, false)).toBe(false)
  }
})
