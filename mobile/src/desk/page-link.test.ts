import { expect, it } from 'vitest'
import { cutPages, nameOfPage, pageIn, pageOfLink, pageTyped } from './page-link'

const here = (port: number, path = '/', host = 'localhost') => ({ port, host, path })
const file = (name: string, after = '') => ({ file: name, after })

it('knows pages of the computer from other addresses', () => {
  expect(pageIn('http://localhost:5173/a?b#c')).toEqual(here(5173, '/a?b#c'))
  expect(pageIn('localhost')).toEqual(here(80))
  expect(pageIn('127.0.0.1:8000?x')).toEqual(here(8000, '/?x', '127.0.0.1'))
  // A server that listens everywhere calls itself so.
  expect(pageIn('http://0.0.0.0:3000')).toEqual(here(3000))
  expect(pageIn('http://[::1]:3000/')).toEqual(here(3000))
  expect(pageIn('app.localhost:3000')).toEqual(here(3000, '/', 'app.localhost'))
  for (const other of [
    'https://localhost:5173', 'http://localhost.example.com', 'http://192.168.1.8:5173', 'http://example.com/a.html',
    'localhost:99999', 'localhost:0', 'user@localhost:80', 'localhost5173', ''
  ]) {
    expect(pageIn(other), other).toBeUndefined()
  }
})

it('knows HTML files from what only ends like one', () => {
  expect(pageIn('docs/a.html')).toEqual(file('docs/a.html'))
  expect(pageIn('/tmp/my page.html?a=1#b')).toEqual(file('/tmp/my page.html', '?a=1#b'))
  expect(pageIn('~/样例.HTM')).toEqual(file('~/样例.HTM'))
  expect(pageIn('src/a.html:12:3')).toEqual(file('src/a.html'))
  for (const other of ['open a.html', '*.html', '.html', 'src/.html', 'a.html.ts', '<a href="b.html">', 'a.md']) {
    expect(pageIn(other), other).toBeUndefined()
  }
  expect(pageOfLink('docs/%E6%A0%B7%E4%BE%8B.html')).toEqual(file('docs/样例.html'))
  // The computer reads these.
  expect(pageOfLink('file:///tmp/a%20b.html')).toEqual(file('file:///tmp/a%20b.html'))
  expect(pageOfLink('%zz.html')).toBeUndefined()
})

it('finds them within a text', () => {
  const found = (text: string) => cutPages(text).filter((_, at) => at % 2)
  expect(found('已写到docs/demo.html，请看 localhost:5173/a。')).toEqual(['docs/demo.html', 'localhost:5173/a'])
  expect(found('See ./a.html, /tmp/b-c/d.html. And http://127.0.0.1:80/x?y=1).')).toEqual([
    './a.html', '/tmp/b-c/d.html', 'http://127.0.0.1:80/x?y=1'
  ])
  expect(found('https://example.com/a.html a.html.ts and plain HTML')).toEqual([])
  expect(cutPages('nothing')).toEqual(['nothing'])
  expect(cutPages('a b.html c')).toEqual(['a ', 'b.html', ' c'])
})

it('takes what is typed, and tells it back the same', () => {
  expect(pageTyped(' 5173 ')).toEqual(here(5173))
  expect(pageTyped(':5173/a')).toEqual(here(5173, '/a'))
  expect(pageTyped('example.com')).toBeUndefined()
  for (const name of ['localhost:5173/a?b', '127.0.0.1:8000', 'localhost', 'docs/a.html#b', '/tmp/a b.html']) {
    expect(nameOfPage(pageTyped(name)!)).toBe(name)
  }
})
