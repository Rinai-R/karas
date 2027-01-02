/** What runs in a page while it is marked up. It only answers: what is at a point, and where that is
 * now. Marks are made and drawn by the app, which takes what this says for the page's own words, as
 * the page can change all of it.
 *
 * One finger is for marking then, so the page doesn't hear of it. Two scroll and zoom as always. */
const SCRIPT = String.raw`(() => {
  const NAME = '__karasMarkup'
  if (window[NAME]) return window[NAME].on()
  // In the app on the phone, or beside a conversation on the Mac.
  const app = window.ReactNativeWebView ?? window.webkit?.messageHandlers?.karasMarkup
  const say = (what) => app?.postMessage(JSON.stringify(what))
  // By mark: the element, while it is there, and what it is known by.
  const known = new Map()
  const swallowed = ['click', 'auxclick', 'dblclick', 'contextmenu', 'mousedown', 'mouseup', 'mouseover', 'mousemove',
    'pointerdown', 'pointerup', 'pointermove', 'pointerover', 'touchstart', 'touchmove', 'touchend', 'submit', 'dragstart', 'selectstart']
  // Android settles what a touch may do as its first finger moves, and a second may come after that.
  const apple = /iPhone|iPad|Macintosh/.test(navigator.userAgent)
  let style, watched = [], told = '', due = false, changed = true, timer, observer, pointed

  const swallow = (event) => {
    event.stopImmediatePropagation()
    // Of touches only those that would scroll with one finger.
    const leads = event.type === 'touchmove' ? !apple && event.touches.length < 2 : !/^(touch|pointer)/.test(event.type)
    if (event.cancelable && leads) event.preventDefault()
    // From a screen reader there is no touch before it.
    if (event.type === 'click' && event.isTrusted) say({ clicked: onScreen(event.clientX, event.clientY) })
  }

  const view = () => {
    const v = window.visualViewport
    return v ? { left: v.offsetLeft, top: v.offsetTop, scale: v.scale } : { left: 0, top: 0, scale: 1 }
  }
  const onScreen = (x, y) => {
    const v = view()
    return { x: (x - v.left) * v.scale, y: (y - v.top) * v.scale }
  }
  const placeOf = (element) => {
    const box = element.getBoundingClientRect()
    const { scale } = view()
    return { ...onScreen(box.left, box.top), width: box.width * scale, height: box.height * scale, scale }
  }

  const deepest = (x, y) => {
    let element = document.elementFromPoint(x, y)
    while (element?.shadowRoot) {
      const inner = element.shadowRoot.elementFromPoint(x, y)
      if (!inner || inner === element) break
      element = inner
    }
    // What a drawing is made of says less than the drawing.
    return element?.closest?.('svg') ?? element
  }

  const partOf = (element) => {
    const tag = element.localName
    const test = element.getAttribute('data-testid')
    if (test) return tag + '[data-testid=' + JSON.stringify(test) + ']'
    if (element.id && !/\d{3,}|^:|^radix-/.test(element.id)) return tag + '#' + CSS.escape(element.id)
    const classes = [...element.classList].filter((name) => /^[a-z][\w-]*$/i.test(name) && !/\d{3,}|__|^css-/.test(name)).slice(0, 2)
    return tag + classes.map((name) => '.' + CSS.escape(name)).join('')
  }
  const INTO = ' >>> '
  const selectorOf = (element) => {
    const root = element.getRootNode()
    return (root.host ? selectorOf(root.host) + INTO : '') + selectorIn(root, element)
  }
  const selectorIn = (root, element) => {
    const isOne = (selector) => { try { return root.querySelectorAll(selector).length === 1 } catch { return false } }
    let path = ''
    for (let at = element; at && at.nodeType === 1; at = at.parentElement) {
      let part = partOf(at)
      if (!isOne(part + path) && at.parentElement) {
        const alike = [...at.parentElement.children].filter((other) => other.localName === at.localName)
        if (alike.length > 1) part += ':nth-of-type(' + (alike.indexOf(at) + 1) + ')'
      }
      path = part + path
      if (isOne(path)) return path
      path = ' > ' + path
    }
    return path.replace(/^ > /, '')
  }

  // Where frameworks say it in development.
  const sourceOf = (element) => {
    const short = (file, line) => {
      const path = String(file).replace(/^\w+:\/\/[^/]+\//, '').replace(/[?#].*$/, '').replace(/^\/?@fs/, '')
      return path && !/node_modules/.test(path) ? path + (line ? ':' + line : '') : ''
    }
    for (let at = element; at; at = at.parentElement) {
      const astro = at.getAttribute('data-astro-source-file')
      if (astro) return short(astro, (at.getAttribute('data-astro-source-loc') || '').split(':')[0])
      const inspected = at.getAttribute('data-inspector-relative-path') || at.getAttribute('data-v-inspector')
      if (inspected) return short(inspected, at.getAttribute('data-inspector-line'))
      const svelte = at.__svelte_meta?.loc
      if (svelte?.file) return short(svelte.file, svelte.line)
      for (let vue = at.__vueParentComponent; vue; vue = vue.parent) {
        const file = short(vue.type?.__file ?? '')
        if (file) return file
      }
      const key = Object.keys(at).find((name) => name.startsWith('__reactFiber$'))
      for (let fiber = key && at[key]; fiber; fiber = fiber._debugOwner ?? fiber.return) {
        const said = fiber._debugSource
        if (said) return short(said.fileName, said.lineNumber)
        // From React 19 on only the stack tells, whose lines are those of what was built.
        for (const line of String(fiber._debugStack?.stack ?? '').split('\n')) {
          const file = /(https?:\/\/[^\s)]+?):\d+:\d+/.exec(line)?.[1]
          const name = file && short(file)
          if (name && !/^(@|\.vite|_next\/static\/chunks\/node)/.test(name)) return name
        }
      }
    }
    return ''
  }

  const flat = (text, most) => String(text ?? '').replace(/[\s\p{Cc}]+/gu, ' ').trim().slice(0, most).trim()

  // How it begins is enough to know a text by, and all of a page would take long to read.
  const wordsOf = (element) => {
    const texts = document.createTreeWalker(element, NodeFilter.SHOW_TEXT)
    let words = ''
    while (words.length < 200 && texts.nextNode()) {
      if (!/^(script|style)$/.test(texts.currentNode.parentElement?.localName)) words = flat(words + ' ' + texts.currentNode.data.slice(0, 2000), 200)
    }
    const said = ['aria-label', 'alt', 'placeholder', 'src'].map((name) => element.getAttribute(name)).find(Boolean)
    return words || flat(said ?? element.cloneNode(false).outerHTML, 200)
  }
  const aroundOf = (element, own) => {
    for (let at = element.parentElement; at; at = at.parentElement) {
      const words = wordsOf(at)
      if (words.length > own.length && !words.startsWith('<')) return words
    }
    return ''
  }
  const alike = (root, name, own) => [...root.querySelectorAll(CSS.escape(name))].filter((other) => wordsOf(other) === own)
  const signsOf = (element) => {
    const [name, own] = [element.localName, wordsOf(element)]
    return { name, own, around: aroundOf(element, own), alone: alike(element.getRootNode(), name, own).length === 1 }
  }
  // How much of some words is there still.
  const kept = (was, now) => {
    const there = new Set(now.split(' '))
    return was.length ? was.filter((word) => there.has(word)).length / was.length : 0
  }

  // The thing a mark is on, in a page that was made anew. Another one in its place isn't it: a mark on
  // the wrong thing is worse than none.
  const seek = (selector, { name, own, around, alone }) => {
    const parts = selector.split(INTO)
    const last = parts.pop()
    let root = document, there
    try {
      for (const host of parts) root = root?.querySelector(host)?.shadowRoot
      there = root?.querySelector(last)
    } catch {}
    if (!root) return null
    // A name that someone gave it stays when its words change. One with a number may be that of a place.
    const named = /(?:#|\[data-testid=)[^\s>]*$/.exec(last)?.[0]
    if (named && !/\d|:nth/.test(named)) return there?.localName === name ? there : null
    const same = alike(root, name, own)
    const exact = same.filter((other) => aroundOf(other, own) === around)
    if (exact.length) return exact.length === 1 ? exact[0] : exact.find((other) => other === there) ?? null
    const others = around.split(' ').filter((word) => !own.split(' ').includes(word))
    return alone && same.length === 1 && kept(others, aroundOf(same[0], own)) >= 0.5 ? same[0] : null
  }

  const isStill = (element, signs) => {
    if (!element?.isConnected) return false
    const own = wordsOf(element)
    const around = aroundOf(element, own)
    const was = signs.own.split(' ')
    // In something large a little may always change, such as a clock.
    if (own === signs.own ? around !== signs.around : was.length < 12 || kept(was, own) < 0.8) return false
    Object.assign(signs, { own, around })
    return true
  }
  const find = ({ id, selector, signs }) => {
    const mark = known.get(id) ?? { element: null, signs: signs && { ...signs } }
    if (mark.element?.isConnected && !changed) return mark.element
    if (!mark.signs) return null
    if (!isStill(mark.element, mark.signs)) {
      mark.element = seek(selector, mark.signs)
      if (mark.element) mark.signs = signsOf(mark.element)
    }
    known.set(id, mark)
    return mark.element
  }
  const htmlOf = (element) => {
    const whole = element.outerHTML
    if (whole.length <= 280) return whole
    const alone = element.cloneNode(false).outerHTML
    const end = alone.lastIndexOf('</')
    return flat(end < 0 ? alone : alone.slice(0, end), 240) + '…'
  }
  const about = (element) => ({
    selector: flat(selectorOf(element), 300),
    tag: flat(partOf(element), 60),
    text: flat(element.innerText ?? element.getAttribute('aria-label') ?? '', 120)
      || flat(element.getAttribute('alt') || element.getAttribute('placeholder') || element.getAttribute('aria-label'), 120),
    html: flat(htmlOf(element), 300),
    source: flat(sourceOf(element), 200),
    url: flat(location.href, 500),
    width: innerWidth,
    place: placeOf(element),
    signs: signsOf(element)
  })
  const know = (id, element) => known.set(id, { element, signs: signsOf(element) })

  // The smallest thing that has nearly all of what was drawn in it.
  const under = ({ x, y, width, height }) => {
    const area = Math.max(1, width * height)
    const holds = (element) => {
      const p = placeOf(element)
      const across = Math.min(p.x + p.width, x + width) - Math.max(p.x, x)
      const down = Math.min(p.y + p.height, y + height) - Math.max(p.y, y)
      // Something drawn straight has no area.
      return across >= width * 0.8 && down >= height * 0.8 && across * down >= area * 0.7 - 1
    }
    const v = view()
    let element = deepest((x + width / 2) / v.scale + v.left, (y + height / 2) / v.scale + v.top)
    while (element?.parentElement && !holds(element)) element = element.parentElement
    return element ?? document.documentElement
  }

  const tell = () => {
    due = false
    const places = {}
    for (const mark of watched) {
      const element = find(mark)
      // What is hidden has no place, and would seem to be in the corner.
      places[mark.id] = element?.getClientRects().length ? placeOf(element) : null
    }
    changed = false
    const text = JSON.stringify(places)
    if (text !== told) {
      told = text
      say({ places })
    }
  }
  const soon = () => {
    if (!due && watched.length) {
      due = true
      requestAnimationFrame(tell)
    }
  }

  const listen = (how) => {
    swallowed.forEach((type) => window[how](type, swallow, { capture: true, passive: false }))
    window[how]('scroll', soon, { capture: true, passive: true })
    window[how]('resize', soon)
    window.visualViewport?.[how]('scroll', soon)
    window.visualViewport?.[how]('resize', soon)
  }

  window[NAME] = {
    on() {
      if (style) return
      style = document.createElement('style')
      style.textContent = '*{touch-action:' + (apple ? 'pinch-zoom' : 'manipulation') + '!important;-webkit-user-select:none!important;user-select:none!important;-webkit-touch-callout:none!important}'
      document.documentElement.append(style)
      listen('addEventListener')
      const look = () => { changed = true; soon() }
      observer = new MutationObserver(look)
      observer.observe(document, { childList: true, characterData: true, subtree: true })
      // Pages also move without being scrolled, and change where that isn't told.
      timer = setInterval(look, 400)
    },
    off() {
      style?.remove()
      style = undefined
      clearInterval(timer)
      observer?.disconnect()
      listen('removeEventListener')
    },
    at(ask, id, x, y) {
      const v = view()
      const element = deepest(x / v.scale + v.left, y / v.scale + v.top)
      if (element) know(id, element)
      say({ ask, found: element ? about(element) : null })
    },
    // What the pointer is on, which is asked for often: no more than it takes to show that.
    point(x, y) {
      const v = view()
      pointed = x === undefined ? null : deepest(x / v.scale + v.left, y / v.scale + v.top)
      say({ pointed: pointed ? { tag: flat(partOf(pointed), 60), place: placeOf(pointed) } : null })
    },
    // The same by key: to the one beside it, into it or out of it.
    step(way) {
      const from = pointed?.isConnected ? pointed : null
      const next = { next: 'nextElementSibling', back: 'previousElementSibling', into: 'firstElementChild', out: 'parentElement' }[way]
      let to = from ? from[next] : document.body
      while (to && !to.getClientRects().length && /^(next|back)$/.test(way)) to = to[next]
      if (to && to !== document.documentElement) pointed = to
      if (!pointed) return
      pointed.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' })
      say({ pointed: { tag: flat(partOf(pointed), 60), place: placeOf(pointed) } })
    },
    take(ask, id) {
      if (pointed?.isConnected) know(id, pointed)
      say({ ask, found: pointed?.isConnected ? about(pointed) : null })
    },
    over(ask, id, box) {
      const element = under(box)
      know(id, element)
      say({ ask, found: about(element) })
    },
    watch(marks) {
      watched = marks
      told = ''
      changed = true
      soon()
    },
    // Into what is left of the screen.
    show(id) {
      const element = known.get(id)?.element
      if (!element) return
      const { y, height } = placeOf(element)
      const room = (window.visualViewport?.height ?? innerHeight) * view().scale
      if (y < 8 || y + Math.min(height, room - 16) > room - 8) {
        element.scrollIntoView({ block: height > room ? 'start' : 'center', behavior: 'instant' })
      }
      soon()
    }
  }
  window[NAME].on()
  // Nothing is known here yet of what was marked before.
  say({ started: flat(location.href, 500) })
})(); true`

const call = (what: string): string => `window.__karasMarkup?.${what}; true`

/** A mark the page tells the place of, and what its thing is known by. */
export type Watched = { id: string; selector: string; signs?: object }

export const markup = {
  start: SCRIPT,
  stop: call('off()'),
  at: (ask: number, id: string, x: number, y: number): string => call(`at(${ask}, ${JSON.stringify(id)}, ${x}, ${y})`),
  over: (ask: number, id: string, box: object): string => call(`over(${ask}, ${JSON.stringify(id)}, ${JSON.stringify(box)})`),
  watch: (marks: Watched[]): string => call(`watch(${JSON.stringify(marks)})`),
  show: (id: string): string => call(`show(${JSON.stringify(id)})`)
}
