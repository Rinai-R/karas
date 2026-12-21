// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import {
  BuiltinActionType,
  createParser,
  Renderer,
  type ActionEvent,
  type ParseResult
} from '@openuidev/react-lang'
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { isValidOpenUiRoot, openUiLibrary } from './openui-library'

const skill = readFileSync(
  join(
    import.meta.dirname,
    '../../../../../../../resources/native-chat-visuals/skills/karas-openui/SKILL.md'
  ),
  'utf8'
)
const examples = Array.from(
  skill.matchAll(/```openui\r?\n([\s\S]*?)\r?\n```/g),
  (match) => match[1]!
)
const parser = createParser(openUiLibrary.toJSONSchema(), openUiLibrary.root)

afterEach(cleanup)

function renderCard(response: string, streaming = false) {
  const onAction = vi.fn<(event: ActionEvent) => void>()
  const onParseResult = vi.fn<(result: ParseResult | null) => void>()
  const { container } = render(
    <Renderer
      library={openUiLibrary}
      response={response}
      isStreaming={streaming}
      onAction={onAction}
      onParseResult={onParseResult}
      publishObservability={false}
    />
  )
  if (!streaming) {
    const result = onParseResult.mock.lastCall?.[0]
    expect(result?.meta.errors).toEqual([])
    expect(result?.meta.unresolved).toEqual([])
    expect(isValidOpenUiRoot(result?.root)).toBe(true)
  }
  return { container, onAction }
}

describe('Karas OpenUI components', () => {
  it('renders the weekly report from the bundled skill and submits only after a choice', () => {
    const { container, onAction } = renderCard(examples[0]!)
    expect(screen.getByRole('heading').textContent).toBe('Weekly report')
    expect(screen.getByText('Completed', { selector: 'div' })).toBeTruthy()
    expect(screen.getByText('42')).toBeTruthy()
    expect(screen.getByText('+6')).toBeTruthy()
    expect(screen.getByText('On track').getAttribute('data-variant')).toBe('success')
    expect(container.querySelectorAll('svg circle')).toHaveLength(3)
    expect(screen.getByRole('cell', { name: 'Engineering' }).parentElement?.textContent).toContain(
      '24'
    )
    const send = screen.getByRole('button', { name: 'Send selection' })
    fireEvent.click(send)
    expect(onAction).not.toHaveBeenCalled()
    expect(screen.getByRole('alert')).toBeTruthy()
    const monthly = screen.getByRole('radio', { name: 'Monthly' })
    fireEvent.click(monthly)
    expect(monthly.getAttribute('aria-checked')).toBe('true')
    fireEvent.change(screen.getByRole('textbox', { name: 'Comments' }), {
      target: { value: 'Share totals' }
    })
    expect(screen.getByDisplayValue('Share totals')).toBe(screen.getByRole('textbox'))
    expect(screen.queryByRole('alert')).toBeNull()
    expect(onAction).not.toHaveBeenCalled()
    fireEvent.click(send)
    expect(onAction).toHaveBeenCalledExactlyOnceWith({
      type: BuiltinActionType.ContinueConversation,
      params: {},
      humanFriendlyMessage: 'Send selection',
      formName: 'report',
      formState: {
        report: {
          period: { componentType: 'Choice', value: 'Monthly' },
          note: { componentType: 'Input', value: 'Share totals' }
        }
      }
    })
  })

  it('switches the release review panels and emits the standalone button label', () => {
    const { container, onAction } = renderCard(examples[1]!)
    expect(screen.getByRole('heading').textContent).toBe('Release review')
    expect(screen.getByRole('tab', { name: 'Progress', selected: true })).toBeTruthy()
    expect(container.querySelector('[aria-current="step"]')?.textContent).toContain('Review')
    expect(container.querySelectorAll('svg rect')).toHaveLength(2)
    expect(screen.queryByText('Build ready')).toBeNull()
    fireEvent.mouseDown(screen.getByRole('tab', { name: 'History' }), { button: 0 })
    const history = screen.getByRole('tabpanel', { name: 'History' })
    expect(within(history).getByText('09:15').parentElement?.textContent).toContain(
      'Review started'
    )
    expect(screen.queryByText('Prepare')).toBeNull()
    expect(onAction).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Show pending checks' }))
    expect(onAction).toHaveBeenCalledExactlyOnceWith({
      type: BuiltinActionType.ContinueConversation,
      params: {},
      humanFriendlyMessage: 'Show pending checks',
      formName: undefined,
      formState: {}
    })
  })

  it('keeps field values scoped by form and validates required checkboxes and dropdowns', () => {
    const { onAction } = renderCard(`root = Card("Options", [first, second])
first = Form("a", [Input("item", "Item")], "Add")
second = Form("b", [Select("item", "Priority", ["High", "Low"], true), Checkbox("ok", "Confirm", true)], "Save")`)
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Private to a' } })
    const save = screen.getByRole('button', { name: 'Save' })
    fireEvent.click(save)
    expect(screen.getAllByRole('alert')).toHaveLength(2)
    fireEvent.change(screen.getByRole('combobox'), { target: { value: 'Low' } })
    fireEvent.click(save)
    expect(screen.getByRole('checkbox').getAttribute('aria-invalid')).toBe('true')
    expect(onAction).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(save)
    expect(onAction.mock.lastCall?.[0].formState).toEqual({
      b: {
        item: { componentType: 'Select', value: 'Low' },
        ok: { componentType: 'Checkbox', value: true }
      }
    })
  })

  it('keeps streaming controls inert while displaying literal text and a description', () => {
    const { container, onAction } = renderCard(
      `root = Card("Preview", [body, form, Button("Next")], "Details")
body = Text("<img src='nope'> **plain**")
form = Form("reply", [Input("note", "Note")], "Submit")`,
      true
    )
    expect(screen.getByText('Details')).toBeTruthy()
    expect(screen.getByText("<img src='nope'> **plain**")).toBeTruthy()
    expect(container.querySelector('img')).toBeNull()
    expect(screen.getByRole('textbox').hasAttribute('disabled')).toBe(true)
    for (const button of screen.getAllByRole('button')) {
      expect(button.hasAttribute('disabled')).toBe(true)
      fireEvent.click(button)
    }
    expect(onAction).not.toHaveBeenCalled()
  })

  it('draws bars on both sides of zero and exposes the original signed values', () => {
    const { container } = renderCard(
      'root = Card("Net", [BarChart("Delta", ["A", "B", "C"], [-3, 0, 6])])'
    )
    const bars = Array.from(container.querySelectorAll('rect'), (rect) => ({
      top: Number(rect.getAttribute('y')),
      height: Number(rect.getAttribute('height'))
    }))
    expect(bars).toHaveLength(3)
    expect(bars[0]!.height).toBeGreaterThan(0)
    expect(bars[1]!.height).toBe(0)
    expect(bars[2]!.height).toBeCloseTo(2 * bars[0]!.height)
    expect(bars[0]!.top).toBeCloseTo(bars[2]!.top + bars[2]!.height)
    fireEvent.click(screen.getByRole('button'))
    const data = screen.getByRole('table', { name: 'Delta' })
    expect(
      within(data)
        .getAllByRole('row')
        .map((row) => row.textContent)
        .slice(1)
    ).toEqual(['A-3', 'B0', 'C6'])
  })

  it('handles flat, single-point and empty series without drawing invalid coordinates', () => {
    const { container } = renderCard(`root = Card("Series", [flat, one, empty, none])
flat = BarChart("Flat", ["A", "B"], [0, 0])
one = LineChart("Single", ["Only"], [-2])
empty = LineChart("No lines", [], [])
none = BarChart("No bars", [], [])`)
    expect(container.querySelectorAll('figure svg')).toHaveLength(2)
    expect(container.querySelector('circle title')?.textContent).toBe('Only · -2')
    expect(
      Array.from(container.querySelectorAll('rect'), (rect) => rect.getAttribute('height'))
    ).toEqual(['0', '0'])
    expect(container.innerHTML).not.toMatch(/NaN|Infinity/)
    expect(screen.getAllByRole('button')).toHaveLength(2)
  })
})

describe('final OpenUI tree validation', () => {
  it.each([
    'Card("Nested", [])',
    'Input("bare", "Bare")',
    'Grid(1, [Button("Wrong child")])',
    'Grid(4, [Text("Overflow")])',
    'Grid(1.5, [])',
    'Tab("Bare", [])',
    'Tabs([Text("Wrong child")])',
    'Tabs([Tab("A", []), Tab("A", [])])',
    'Tabs([Tab("A", []), Tab("Hidden", [Form("f", [], "Go")])])',
    'Form("f", [Text("Wrong child")], "Go")',
    'Form("f", [Input("x", "First"), Checkbox("x", "Second")], "Go")',
    'Form("f", [], "Go"), Form("f", [], "Again")',
    'Form("f", [Choice("x", "X", ["a", "a"])], "Go")',
    'Form("f", [Select("x", "X", [" "])], "Go")',
    'Form("f", [Input("__proto__", "X")], "Go")',
    'Form("constructor", [], "Go")',
    'Button(" ")',
    'Table(["A", "B"], [[1]])',
    'Table(["A"], [[false]])',
    'Table([], [])',
    'Steps(["A"], 0)',
    'Steps(["A"], 2)',
    'Timeline([["Time"]])',
    'LineChart("Missing", ["A"], [])',
    `Form("f", [${Array.from({ length: 21 }, (_, i) => `Input("f${i}", "field")`).join(',')}], "Send")`,
    `Table(${JSON.stringify(Array(13).fill('Column'))}, [])`,
    `Table(["A"], ${JSON.stringify(Array.from({ length: 101 }, () => [1]))})`,
    `BarChart("Over", ${JSON.stringify(Array(201).fill('a'))}, ${JSON.stringify(Array(201).fill(1))})`
  ])('rejects invalid children or shapes (case %#)', (children) => {
    const result = parser.parse(`root = Card("Invalid", [${children}])`)
    expect(result.meta.errors).toEqual([])
    expect(isValidOpenUiRoot(result.root)).toBe(false)
  })

  it('checks the props of nested children, including invalid tones and non-finite values', () => {
    const root = parser.parse('root = Card("Summary", [])').root!
    for (const [typeName, props] of [
      ['Badge', { text: 'State', tone: 'unknown' }],
      ['KPI', { label: 'Count', value: 1 }],
      ['LineChart', { title: 'Plot', labels: ['A'], values: [Infinity] }],
      ['Text', { text: 'Open', url: 'https://example.com' }]
    ] as const) {
      const child = { type: 'element', typeName, props, partial: false }
      expect(isValidOpenUiRoot({ ...root, props: { title: 'Summary', children: [child] } })).toBe(
        false
      )
    }
  })

  it('rejects a non-card root, a partial node and undeclared props', () => {
    const root = parser.parse('root = Card("Summary", [Text("Here")])').root!
    expect(isValidOpenUiRoot(root)).toBe(true)
    expect(isValidOpenUiRoot(parser.parse('root = Text("Here")').root)).toBe(false)
    expect(isValidOpenUiRoot({ ...root, partial: true })).toBe(false)
    expect(isValidOpenUiRoot({ ...root, props: { ...root.props, style: 'color: red' } })).toBe(
      false
    )
  })
})
