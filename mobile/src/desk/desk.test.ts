import { expect, it } from 'vitest'
import { encodeBase64Url } from '../link/pairing-encoding'
import { firstLines, inlineOf, isPlain, letterStart, linesOf, picturesOf, readLetter, type Node } from '../ui/marks'
import { readInvite } from './invite'
import { blocks, called, merge, quotation, rows, turns, voice, written } from './items'
import { held, onward } from './reading'
import type { Item, Sender } from './types'

const say = (id: string, text = id): Item => ({ id, time: '', kind: 'assistant', text })
const ids = (list: Item[]): string => list.map((item) => item.id).join('')
const step = (id: string, agents = 0): Item => ({
  id,
  time: '',
  kind: 'step',
  does: 'run',
  name: 'bash',
  summary: '',
  done: true,
  failed: false,
  added: 0,
  removed: 0,
  started: null,
  ended: null,
  agents: Array.from({ length: agents }, () => ({ id: 'x', state: 'done', started: null, ended: null }))
})

it('takes news of a conversation as the computer tells them', () => {
  let had = merge(undefined, { start: 4, from: 4, items: [say('e'), say('f')] })
  // The last one goes on and another follows. The computer doesn't tell of the first anymore.
  had = merge(had, { start: 5, from: 5, items: [say('f'), say('g')] })
  expect([had.start, ids(had.items)]).toEqual([4, 'efg'])
  had = merge(had, { start: 6, from: 7, items: [say('h')] })
  expect([had.start, ids(had.items)]).toEqual([4, 'efgh'])
  // More of the past.
  had = merge(had, { start: 2, from: 2, items: ['c', 'd', 'e', 'f', 'g', 'h'].map((id) => say(id)) })
  expect([had.start, ids(had.items)]).toEqual([2, 'cdefgh'])
  // All of it again, as with a new connection.
  const [, was] = had.items
  had = merge(had, { start: 3, from: 3, items: [say('d'), { ...say('e'), text: 'more' } as Item] })
  expect([had.start, ids(had.items), had.items[1] === was]).toEqual([2, 'cde', true])
  had = merge(had, { start: 2, from: 2, items: ['c', 'd', 'e', 'f', 'g', 'h'].map((id) => say(id)) })
  expect(had.items[1]).toBe(was)
  // Taken back.
  had = merge(had, { start: 2, from: 4, items: [] })
  expect(ids(had.items)).toBe('cd')
  // Another conversation, or one that went on for too long meanwhile.
  expect(merge(had, { start: 3, from: 3, items: [say('x'), say('y')] })).toEqual({ start: 3, items: [say('x'), say('y')] })
  expect(merge(had, { start: 9, from: 9, items: [say('j')] })).toEqual({ start: 9, items: [say('j')] })
})

it('leaves a list as it is for someone who reads further up', () => {
  const key = (letter: string): string => letter.toLowerCase()
  const of = (was: string, now: string): string => held([...was], [...now], key).join('')
  expect(of('cdef', 'cdefgh')).toBe('cdef')
  // What changed or was folded below isn't what one reads, but the past comes in.
  expect(of('cdEf', 'abcde')).toBe('abcdEf')
  // The oldest became part of another line.
  expect(of('cde', 'xdefg')).toBe('xde')
  expect(of('ab', 'xyz')).toBe('xyz')
  const on = (was: string, now: string): string | undefined => onward([...was], [...now], key)?.join('')
  expect(on('ab', 'ABcdefghijklmnop')).toBe('ABcdefghijkl')
  expect(on('ab', 'abcd')).toBeUndefined()
  // The turn at its end was folded.
  expect(on('abXY', 'abcdefghijklmnop')).toBe('abcdefghijkl')
})

it('folds steps and thoughts together, but not those with subagents', () => {
  const list = [say('a'), step('b'), { id: 'c', time: '', kind: 'thinking' } as Item, step('d', 2), step('e')]
  expect(blocks(list).map((b) => (b.kind === 'steps' ? ids(b.items) : b.id))).toEqual(['a', 'bc', 'd', 'e'])
})

it('folds the way to an answer once the turn is over', () => {
  const ask = (id: string): Item => ({ id, time: '', kind: 'user', text: id, images: 0, sender: '' })
  const error: Item = { id: 'x', time: '', kind: 'error', text: 'x' }
  const shape = (items: Item[], working = false, fold = true): string =>
    turns(blocks(items), working, fold)
      .map((b) => (b.kind === 'item' ? b.id + (b.last ? '!' : '') : `(${b.kind === 'turn' ? b.blocks.map((i) => i.id).join('') : ids(b.items)})`))
      .join(' ')
  const items = [ask('1'), step('a'), say('b'), step('c'), say('d'), ask('2'), step('e'), say('f'), step('g'), say('h')]
  expect(shape(items)).toBe('1 (abc) d! 2 (efg) h!')
  // The one at work stays open, and so do all if steps are to be listed.
  expect(shape(items, true)).toBe('1 (abc) d! 2 (e) f (g) h')
  expect(shape(items, false, false)).toBe('1 (a) b (c) d! 2 (e) f (g) h!')
  // Nothing is hidden that went wrong, nor a turn that has no answer.
  expect(shape([ask('1'), step('a'), error, step('b'), say('c')])).toBe('1 (a) x (b) c!')
  expect(shape([ask('1'), step('a'), say('b'), step('c')])).toBe('1 (a) b (c)')
})

it('reads what a topic told a session', () => {
  const end =
    '\n\nNobody in the topic sees this session. Do the work here.\n/bin/Karas topic post ab12 "<text>"   @Name calls'
  expect(
    called(
      '[Topic "Fix "it""] You are Mochi in this group chat with the user and Codex.' +
        '\n\n#3 from the user:\nTwo\n\nparts\nFile: /a/b.ts' +
        '\n\n#5 from Codex, a question:\nReally?' +
        '\n\nAlso new:\n- #4 Codex: hm' +
        end
    )
  ).toEqual({
    title: 'Fix "it"',
    topic: 'ab12',
    posts: [
      { number: 3, name: 'the user', kind: 'note', text: 'Two\n\nparts\nFile: /a/b.ts' },
      { number: 5, name: 'Codex', kind: 'question', text: 'Really?' }
    ]
  })
  expect(called('About [Topic "x"]')).toBeUndefined()
})

it('tells what another session sent from what the user wrote', () => {
  const ann: Sender = {
    name: 'Ann',
    bot: { id: 'ann', name: 'Ann', mascot: 'J1', color: '', photo: false, glyph: 'A' },
    agent: 'omp',
    session: 't2'
  }
  const shop: Sender = { name: 'Shop checkout', bot: null, agent: 'claude', session: 't3' }
  const from = (sender: string, text = 'Do it') => voice({ text, sender }, { t2: ann, 't3 shop': shop })
  expect(from('')).toEqual({ from: 'user' })
  expect(from('t2')).toEqual({ from: 'session', sender: ann })
  expect(from('t3 shop')).toEqual({ from: 'session', sender: shop })
  // Nobody knows it anymore, or the computer is too old to tell.
  const gone = { bot: null, agent: null, session: null }
  expect(from('t9')).toEqual({ from: 'session', sender: { name: 't9', ...gone } })
  expect(from('t9 my review')).toEqual({ from: 'session', sender: { name: 'my review', ...gone } })
  expect(from('t2', '[Topic "Trip"] New').from).toBe('topic')
})

it('estimates how many lines a message takes', () => {
  expect(rows('One\n\nthree')).toBe(3)
  expect(rows('a'.repeat(36))).toBe(1)
  expect(rows('a'.repeat(37))).toBe(2)
  // Chinese letters are twice as wide.
  expect(rows('行'.repeat(18))).toBe(1)
  expect(rows('行'.repeat(19))).toBe(2)
  expect(rows('a'.repeat(36), 1.25)).toBe(2)
})

/** What a letter shows, with marks for how: `<strong>` and so on. */
function shown(nodes: Node[]): string {
  return nodes
    .map((node) => {
      const { type, content, info, meta } = node.token
      if (type === 'inline') {
        return shown(inlineOf(node))
      }
      const own = type === 'softbreak' ? '\n' : type === 'fence' ? content.split('\n').slice(0, node.most).join('\n') : content
      const name = type.replace(/_open$/, '')
      const inside = own + shown(node.children.slice(0, type === 'tbody_open' ? node.most : undefined))
      return ['text', 'softbreak'].includes(type) ? inside : `<${name}${typeof meta === 'string' ? meta : (info ?? '')}>${inside}</${name}>`
    })
    .join('')
}

it('shows what only looks like a mark in a letter as it was written', () => {
  for (const text of [
    'one\n  two\n    at three (a.js:1)\n\ttab',
    'src/__init__.py _tmp_ /var/_cache_/x __name__',
    'src/**/foo/**/*.ts a/*.ts,b/*.ts *.js|*.ts|*.rs',
    '2*3*4 .*a.* count(*), sum(*) "*" or "*" f(*args, **kwargs)',
    'C:\\_new\\*.log \\[x\\] grep "a\\|b" \\\\host',
    'make \\\n  --release',
    '<foo>\n<bar attr="1">x</bar> Vec<std::string> <br> &lt; &amp; &nbsp;',
    'PATH=~/bin:~/x $A/$B',
    'Results\n=======\nok\n--\nbye',
    '[error]: timeout\n[INFO]: started',
    'see main.rs, README.md and a@b.co'
  ]) {
    expect(shown(readLetter(text)), text).toBe(`<paragraph>${text}</paragraph>`)
    expect(isPlain(readLetter(text)), text).toBe(true)
  }
  // Indented after an empty line it is no code.
  expect(isPlain(readLetter('failed:\n\n    at one\n    at two'))).toBe(true)
  // A line below text is a line, not a title.
  expect(shown(readLetter('a\n---\nb'))).toBe('<paragraph>a</paragraph><hr></hr><paragraph>b</paragraph>')
  expect(shown(readLetter('2) a\n5) b'))).toMatch(/list_item2\)>.*list_item5\)>/)
})

it('shows the Markdown in a letter', () => {
  const bold = (text: string): string => `<paragraph>${text.replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')}</paragraph>`
  for (const text of ['**Do** it, **now**.', '加一个**“行程页”**，**不要**改', '**.env** and **/etc/hosts**', '(**a**)']) {
    expect(shown(readLetter(text))).toBe(bold(text))
    expect(isPlain(readLetter(text))).toBe(false)
  }
  for (const text of ['# Goal', '- a', '| a |\n| - |\n| b |', '`a_b`', '~~a~~', '*a*', '[a](b)', 'https://a.b/c', '```\na\n```']) {
    expect(isPlain(readLetter(text)), text).toBe(false)
  }
  // Also right below a tag.
  expect(shown(readLetter('<task>\n# Goal\n</task>'))).toContain('<heading>Goal</heading>')
})

it('shows only whole lines of a long letter', () => {
  const first = (text: string): string => shown(firstLines(readLetter(text), 4))
  const lines = (text: string): number => linesOf(readLetter(text))
  // Four short ones, which aren't worth folding, however far apart they are.
  expect(lines('# A\nb\n\n# C\nd')).toBe(4)
  const code = '```sh\n1\n2\n3\n4\n5\n6\n```'
  expect(lines(code)).toBe(6)
  expect(first(`Run:\n${code}`)).toBe('<paragraph>Run:</paragraph><fencesh>1\n2\n3</fence>')
  const table = `| h |\n| - |\n${'| x |\n'.repeat(6)}`
  expect(lines(table)).toBe(7)
  expect(firstLines(readLetter(table), 4)[0]!.most).toBe(4)
  const list = first('# T\n- a\n- b\n  - c\n  - d\n- e')
  expect(list).toContain('c')
  expect(list).not.toMatch(/[de]</)
  expect(first('# T\na\nb\n\n## U\n- c\n- d')).toBe('<heading>T</heading><paragraph>a\nb</paragraph>')
  // The last paragraph is cut by the phone, which knows its lines.
  expect(firstLines(readLetter(`# T\n${'a'.repeat(400)}`), 4)[1]!.most).toBe(3)
})

// The desktop's tests have the same cases, in `markdown.rs`.
it('tells a folded letter by its first line', () => {
  for (const [text, line] of [
    ['Tests pass.', 'Tests pass.'],
    ['**Done**, see `src/__init__.py` and *.js', 'Done, see src/__init__.py and *.js'],
    ['👍', '👍'],
    ['ok\nall 12 pass', 'ok'],
    ['# Goal\nAdd a **page**.\n\n- one', 'Goal · Add a page.'],
    ['# Goal', 'Goal'],
    ['- one', 'one'],
    ['> quoted', 'quoted'],
    ['See [the plan](https://a.b/c).', 'See the plan.'],
    ['```sh\n\ncd trip\n```', 'cd trip'],
    ['```sh\ncd trip\n```\nRun it.', 'Run it.'],
    ['| Page | State |\n| --- | --- |\n| a | b |', 'Page'],
    ['=====\nbuild ok', 'build ok'],
    ['![the page](a.png)', 'the page'],
    ['', '']
  ] as const) {
    expect(letterStart(readLetter(text)), text).toBe(line)
  }
})

it('shows pictures that stand alone in a letter and keeps other tags', () => {
  const tag = '<img src="a_b/*c*.png?x=1&amp;y=2" alt="_x_">'
  const picture = (id: string, src: string | null) => ({ id, src, width: null, height: null })
  const told = [picture('sent', null), picture('file', '/files/t1/a.png'), picture('text', 'a_b/*c*.png?x=1&y=2')]
  const read = (text: string): [string, number, string] => {
    const { within, beside } = picturesOf(readLetter(text), told)
    return [shown(readLetter(text)), within, beside.map(({ id }) => id).join(' ')]
  }
  const image = '<paragraph><image>_x_</image></paragraph>'
  expect(read(tag)).toEqual([image, 1, 'sent file'])
  expect(read(`Look:\n${tag}\nIt is __new__.`)).toEqual([
    `<paragraph>Look:</paragraph>${image}<paragraph>It is __new__.</paragraph>`,
    1,
    'sent file'
  ])
  expect(read(`${tag}\n<foo> __new__\n  ok`)[0]).toBe(`${image}<paragraph><foo> __new__\n  ok</paragraph>`)
  expect(read(`- ${tag}`).slice(1)).toEqual([1, 'sent file'])
  expect(read('Look:\n<img\n  src="a_b/*c*.png?x=1&y=2"\n/>').slice(1)).toEqual([1, 'sent file'])
  expect(read('<iframe src="https://a.b" title="Demo"></iframe>')[0]).toBe('<paragraph><link>Demo</link></paragraph>')
  for (const text of [
    'warn: <img src="a.png"> has no alt',
    'found:\n  <img src="a.png">\nin a.html',
    '<img alt="x">',
    '<img src="a.png',
    '<p><img src="a.png"></p>'
  ]) {
    expect(read(text), text).toEqual([`<paragraph>${text}</paragraph>`, 0, 'sent file text'])
  }
  expect(read('```\n<img src="a.png">\n```')[1]).toBe(0)
})

it('quotes how a message starts', () => {
  expect(quotation('# Goal\r\n\r\n- one\n- two\n- three')).toBe('> # Goal\n>\n> - one\n> - two')
})

it('only takes a code that is an invitation', () => {
  const invite = { server: 'https://a.b', ticket: 't', host: { deviceId: 'd', identityKey: 'k' }, expiresAt: 1 }
  const code = (value: unknown): string => encodeBase64Url(new TextEncoder().encode(JSON.stringify(value)))
  expect(readInvite(` ${code(invite)}\n`)).toEqual(invite)
  expect(readInvite(code({ ...invite, host: null }))).toBeUndefined()
  expect(readInvite('https://example.com')).toBeUndefined()
})

it('tells files that went with a message from what was written', () => {
  const at = '@/Users/me/state/herdr-core/default/files/t6'
  expect(written(`${at}/a b.txt\n${at}/c.pdf\nRead\nthese`)).toEqual({ files: ['a b.txt', 'c.pdf'], text: 'Read\nthese' })
  expect(written(`${at}/a.txt`)).toEqual({ files: ['a.txt'], text: '' })
  expect(written('@/etc/hosts is odd')).toEqual({ files: [], text: '@/etc/hosts is odd' })
})
