import { expect, it } from 'vitest'
import cases from '../../../desktop/crates/karas-gpui/src/content/reply_cases.json'
import { mend, settledTo } from '../desk/pace'
import { columnsIn, inlineOf, metaOf, readAnswer, readLetter, type Node } from './marks'

/** The words of an answer, as `told` in the desktop's `markdown.rs`. */
function told(nodes: Node[]): string {
  const line = (parts: Node[]): string =>
    parts
      .map(({ token, children }) =>
        token.type === 'softbreak' ? ' '
        : token.type === 'hardbreak' ? '\n'
        : token.type === 'math_inline' ? ` ${token.content} `
        : token.content + line(children)
      )
      .join('')
  const all: string[] = []
  const read = (list: Node[]): void => {
    for (const node of list) {
      const { token, children } = node
      const { callout, title } = metaOf(token)
      if (callout) {
        all.push(`${callout[0]!.toUpperCase()}${callout.slice(1)}(${title ? line(inlineOf({ token: title, children: [] })) : ''}`)
        read(children)
        all.push(')')
      } else if (token.type === 'inline') {
        all.push(line(inlineOf(node)))
      } else if (token.type === 'math_block') {
        all.push(`math:${token.content}`)
      } else if (token.type === 'fence' || token.type === 'code_block') {
        all.push(`code:${token.content.trim()}`)
      } else {
        read(children)
      }
    }
  }
  read(nodes)
  // Cells keep the room around them.
  return all.filter((text) => text.trim()).join('|').trim()
}

// The desktop runs the same cases, in `markdown.rs`.
for (const [kind, all] of Object.entries(cases)) {
  it(`reads ${kind} as the desktop does`, () => {
    expect(Object.fromEntries(all.map(([text]) => [text, told(readAnswer(text!))]))).toEqual(
      Object.fromEntries(all.map(([text, words]) => [text, words!.trim()]))
    )
  })
}

it('shows no mark while an answer is written', () => {
  const whole =
    'Before.\n\n::::warning The title\nWords.\n\n- one\n  $$\n  \\frac{a}{b}\n  $$\n\n:::tip\nIn <kbd>Cmd</kbd>.\n:::\n::::\n\n' +
    '$$\nx + y\n$$\n\n\\[ z \\]\n\n> [!NOTE]\n> Said.\n\n<details open>\n<summary>More</summary>\nHidden.\n</details>\nEnd.'
  for (let end = 1; end <= whole.length; end++) {
    const text = whole.slice(0, end)
    // So little of a tag may as well be a comparison.
    if (end - text.lastIndexOf('<') > 2) {
      const at = settledTo(text)
      const words = [text.slice(0, at), mend(text.slice(at))].map((part) => told(readAnswer(part))).join('|')
      expect(words, text).not.toMatch(/::|\$|\\\[|\[!|[<>]/)
    }
  }
})

it('finds tasks, alignment and what is whole enough to draw', () => {
  const list = readAnswer('- [x] a\n- [ ] b\n- c')[0]!
  expect(list.children.map(({ token }) => metaOf(token).done)).toEqual([true, false, undefined])
  expect(told([list])).toBe('a|b|c')
  const cells = readAnswer('| a | b |\n| - | -: |\n| 1 | 2 |')[0]!.children[1]!.children[0]!.children
  expect(cells.map(({ token }) => token.attrGet('style'))).toEqual([null, 'text-align:right'])
  const closed = (text: string) => readAnswer(text).map(({ token }) => metaOf(token).closed)
  expect(closed('```mermaid\na\n```\n\n$$a$$')).toEqual([true, true])
  expect(['```mermaid\na', '```mermaid', '$$\na'].map(closed)).toEqual([[false], [false], [false]])
})

it('takes only formulas for formulas', () => {
  for (const text of ['It costs $5 or $6.', 'a $ b $ c', '价格 $99 与 $199 不误判', 'x \\$a$ y']) {
    expect(told(readAnswer(text))).toBe(text.replace('\\', ''))
  }
  expect(told(readAnswer('So $\\text{if $a$ or } b$ and $$x_1$$.'))).toBe('So  if $a$ or b  and  x₁ .')
})

it('takes thousands of blocks that never end', () => {
  const depth = (nodes: Node[]): number => Math.max(0, ...nodes.map((node) => 1 + depth(node.children)))
  for (const text of [`${':::note\n'.repeat(5000)}Last words.`, `${':::note '.repeat(5000)}\nLast words.`]) {
    const nodes = readAnswer(text)
    expect(told(nodes)).toContain('Last words.')
    expect(depth(nodes)).toBeLessThan(20)
    expect(mend(text.slice(settledTo(text)))).toContain('Last words.')
  }
})

it('nests no deeper than is drawn, whatever a log has', () => {
  const depth = (nodes: Node[]): number => Math.max(0, ...nodes.map((node) => 1 + depth(node.children)))
  const list = Array.from({ length: 300 }, (_, n) => `${'  '.repeat(n)}- at ${n}\n`).join('')
  for (const text of ['> '.repeat(5000), '- '.repeat(5000), '> - '.repeat(5000), `:::note\n${'> '.repeat(5000)}`, `${list}\n\n`]) {
    for (const nodes of [readAnswer(`${text}Deep.`), readLetter(`${text}Deep.`)]) {
      expect(depth(nodes)).toBeLessThan(20)
      expect(told(nodes)).toMatch(/Deep\.(\|\))?$/)
      expect(told(nodes).includes('at 299')).toBe(text.startsWith('- at'))
    }
  }
})

it('fits a table into the room there is, unless it gets too narrow to read', () => {
  const least = [90, 90, 90]
  expect(columnsIn(360, [60, 60, 60], least)).toEqual([120, 120, 120])
  // Sentences wrap, and what is short stays as it is.
  const wraps = columnsIn(360, [60, 700, 900], least)
  expect(wraps.map(Math.round)).toEqual([60, 150, 150])
  expect(wraps.reduce((sum, width) => sum + width)).toBeLessThanOrEqual(360)
  expect(columnsIn(360, [500, 500, 500], [90, 150, 90]).map(Math.round)).toEqual([105, 150, 105])
  // Six don't fit, and then none is narrower than it has to be.
  expect(columnsIn(360, [500, 500, 60, 500, 500, 500], Array(6).fill(90))).toEqual([90, 90, 60, 90, 90, 90])
})
