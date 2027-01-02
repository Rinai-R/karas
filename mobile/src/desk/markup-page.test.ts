// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { markup, type Watched } from './markup-page'

type Told = { found?: { selector: string; signs?: object }; places?: Record<string, { y: number } | null> }

const tool = (): { off: () => void } | undefined => (window as never)['__karasMarkup']
const run = (script: string): unknown => window.eval(script)
/** Nothing is laid out here, so each element is as far down as the order in which it was first asked for. */
let asked: Element[] = []
let told: Told[] = []

beforeEach(() => {
  vi.useFakeTimers()
  asked = []
  told = []
  Element.prototype.getBoundingClientRect = function (this: Element) {
    if (!asked.includes(this)) {
      asked.push(this)
    }
    return { left: 0, top: asked.indexOf(this), width: 50, height: 1 } as DOMRect
  }
  Element.prototype.getClientRects = function (this: Element) {
    return (this.closest('[hidden]') ? [] : [1]) as unknown as DOMRectList
  }
  Object.assign(window, { ReactNativeWebView: { postMessage: (text: string) => told.push(JSON.parse(text) as Told) } })
  run(markup.start)
})
afterEach(() => {
  tool()?.off()
  Reflect.deleteProperty(window, '__karasMarkup')
  vi.useRealTimers()
})

const page = (html: string): void => {
  document.body.innerHTML = html
}
const list = (...items: string[]): string => `<ul>${items.map((item) => `<li>${item}</li>`).join('')}</ul>`
const rows = (...names: string[]): string => names.map((name) => `<p><b>${name}</b><button>Delete</button></p>`).join('')
const all = (selector: string): Element[] => [...document.querySelectorAll(selector)]

/** Marks an element, and returns what it takes to find it again. */
function mark(element: Element): Watched {
  const root = element.getRootNode() as Document | ShadowRoot
  document.elementFromPoint = () => ('host' in root ? root.host : element)
  if ('host' in root) {
    root.elementFromPoint = () => element
  }
  run(markup.at(1, 'm', 0, 0))
  const { selector, signs } = told.at(-1)!.found!
  const one = { id: 'm', selector, signs }
  run(markup.watch([one]))
  return one
}

/** What the mark is on by now. */
async function on(): Promise<Element | null> {
  await vi.advanceTimersByTimeAsync(900)
  const place = told.findLast(({ places }) => places)!.places!['m']
  return place ? asked[place.y]! : null
}

/** The page is loaded again, and knows nothing of what was marked. */
async function reload(html: string, marked: Watched): Promise<Element | null> {
  tool()?.off()
  Reflect.deleteProperty(window, '__karasMarkup')
  page(html)
  run(markup.start)
  run(markup.watch([marked]))
  return on()
}

it('goes along with a thing when a list is made anew with one more before it', async () => {
  page(list('Apples', 'Pears', 'Plums'))
  const marked = mark(all('li')[1]!)
  expect(await on()).toBe(all('li')[1])
  page(list('Cherries', 'Apples', 'Pears', 'Plums'))
  expect((await on())?.textContent).toBe('Pears')
  expect((await reload(list('Figs', 'Cherries', 'Apples', 'Pears', 'Plums'), marked))?.textContent).toBe('Pears')
})

it('is on nothing while its thing is gone, and on it again once that is back', async () => {
  page(list('Apples', 'Pears', 'Plums'))
  mark(all('li')[1]!)
  page(list('Apples', 'Plums', 'Cherries'))
  expect(await on()).toBeNull()
  page('<i>Loading</i>')
  expect(await on()).toBeNull()
  page(list('Apples', 'Pears', 'Plums'))
  expect(await on()).toBe(all('li')[1])
  all('ul')[0]!.setAttribute('hidden', '')
  expect(await on()).toBeNull()
  all('ul')[0]!.removeAttribute('hidden')
  expect(await on()).toBe(all('li')[1])
})

it('leaves an element that says something else now', async () => {
  page(list('Apples', 'Pears', 'Plums'))
  const pears = all('li')[1]!
  mark(pears)
  pears.textContent = 'Recycled'
  expect(await on()).toBeNull()
  pears.textContent = 'Pears'
  expect(await on()).toBe(pears)
})

it('tells things with the same words apart by what is around them', async () => {
  page(rows('Anna', 'Ben', 'Chris'))
  mark(all('button')[1]!)
  page(rows('Dora', 'Anna', 'Ben', 'Chris'))
  expect(await on()).toBe(all('button')[2])
  page(rows('Anna', 'Chris'))
  expect(await on()).toBeNull()
  // The only one that is left is that of someone else.
  page(rows('Anna'))
  expect(await on()).toBeNull()
  page(rows('Ben'))
  expect(await on()).toBe(all('button')[0])
})

it('finds one of several that are alike after a page was only loaded again', async () => {
  const html = '<div><button>Add</button><button>Add</button><button>Add</button></div><p><svg></svg><svg></svg></p>'
  page(html)
  const add = mark(all('button')[1]!)
  expect(await reload(html, add)).toBe(all('button')[1])
  const drawing = mark(all('svg')[1]!)
  expect(await reload(html, drawing)).toBe(all('svg')[1])
})

it('looks for what was in a shadow root only there', async () => {
  page(`${list('Apples', 'Pears')}<my-card></my-card>`)
  const card = (html: string): ShadowRoot => {
    const host = all('my-card')[0]!
    const root = host.shadowRoot ?? host.attachShadow({ mode: 'open' })
    root.innerHTML = html
    return root
  }
  const marked = mark(card('<li>Apples</li>').querySelector('li')!)
  expect(marked.selector).toBe('my-card >>> li')
  card('')
  expect(await on()).toBeNull()
  const back = card('<li>Apples</li>').querySelector('li')
  expect(await on()).toBe(back)
  expect(await reload(list('Apples'), marked)).toBeNull()
})

it('stays on what has a name of its own, or is large, when a little of it changes', async () => {
  page('<button id="buy">Buy</button><button id="row-2">Two</button>')
  mark(all('button')[0]!)
  page('<button id="buy">Order now</button>')
  expect(await on()).toBe(all('button')[0])
  page('<button id="row-2">Two</button>')
  mark(all('button')[0]!)
  page('<button id="row-2">Three</button>')
  expect(await on()).toBeNull()

  const section = (time: string): string => `<h2>${time}</h2><p>All orders of today, with who made them and what is still open</p>`
  page(`<section>${section('10:41:07')}</section>`)
  mark(all('section')[0]!)
  for (const time of ['10:41:08', '10:41:09', '10:42:00']) {
    all('section')[0]!.innerHTML = section(time)
    expect(await on()).toBe(all('section')[0])
  }
})
