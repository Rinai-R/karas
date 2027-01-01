import { expect, it } from 'vitest'
import { firstOf, mend, onward, settledTo, type Pace } from './pace'

it('lets lumps out evenly and never stays far behind', () => {
  let pace: Pace = { shown: 0, speed: 0 }
  let there = 0
  const steps: number[] = []
  for (let tick = 0; tick < 200; tick++) {
    // 120 characters every half second.
    if (tick % 10 === 0) {
      there += 120
    }
    const before = pace.shown
    pace = onward(pace, there, 0.05)
    steps.push(pace.shown - before)
    expect(there - pace.shown).toBeLessThan(300)
  }
  const settled = steps.slice(40)
  expect(Math.min(...settled)).toBeGreaterThan(5)
  expect(Math.max(...settled)).toBeLessThan(20)
  // What is left at the end doesn't crawl.
  for (let tick = 0; tick < 40; tick++) {
    pace = onward(pace, there, 0.05)
  }
  expect(pace.shown).toBe(there)
})

it('cuts no character in two', () => {
  expect([1, 2, 3].map((count) => firstOf('a😀b', count))).toEqual(['a', 'a', 'a😀'])
})

it('only takes what can no longer change for settled', () => {
  const settled = (text: string): string => text.slice(0, settledTo(text))
  expect(settled('One\n\nTwo\n\nThr')).toBe('One\n\nTwo\n\n')
  expect(settled('One\n\n- a\n\n- b')).toBe('')
  expect(settled('One\n\n```\na\n\nb')).toBe('One\n\n')
  expect(settled('One\n\n**b')).toBe('One\n\n')
  // Neither a block nor a formula is cut in two.
  expect(settled('One\n\n:::note\nA\n\nB\n\nC')).toBe('One\n\n')
  expect(settled('One\n\n::::note\nA\n\n:::tip\nB\n:::\n\nC\n::::\n\nTwo')).toBe('One\n\n::::note\nA\n\n:::tip\nB\n:::\n\nC\n::::\n\n')
  expect(settled('One\n\n$$\na\n\nb')).toBe('One\n\n')
  // What comes may still be a part of what is before it.
  expect(['', '-', '1'].map((next) => settled(`- a\n\n${next}`))).toEqual(['', '', ''])
})

it('ends what a text broke off in', () => {
  const cases: [string, string][] = [
    ['So **bold', 'So **bold**'],
    ['So **', 'So'],
    ['So **bold*', 'So **bold**'],
    ['So **bold**', 'So **bold**'],
    ['Run `ls', 'Run `ls`'],
    ['Run `', 'Run '],
    ['Run `ls`', 'Run `ls`'],
    ['A `**` b', 'A `**` b'],
    ['See [docs](https://a', 'See docs'],
    ['See [docs](https://a.b) x', 'See [docs](https://a.b) x'],
    ['See ![a shot](/tmp/a', 'See'],
    ['See ![a shot](/tmp/a.png)', 'See ![a shot](/tmp/a.png)'],
    ['See <im', 'See'],
    ['See <img src="a.png" alt="x > y', 'See'],
    ['See <img src="a.png"> and <b', 'See <img src="a.png"> and <b'],
    ['Use `<img src="a', 'Use `<img src="a`'],
    ['Press <kbd>Cmd</kb', 'Press <kbd>Cmd'],
    ['<details>\n<summary class="a', '<details>'],
    ['> [!NO', '> [!NO'],
    [':::tip **bo', ':::tip **bo**'],
    ['$$\na ** [b', '$$\na ** [b'],
    ['One\n\n| a | b |\n| -', 'One\n'],
    ['One\n\n| a | b |\n| - | - |\n| 1', 'One\n\n| a | b |\n| - | - |\n| 1'],
    ['```ts\na ** b `', '```ts\na ** b `']
  ]
  expect(cases.map(([text]) => mend(text))).toEqual(cases.map(([, mended]) => mended))
})
