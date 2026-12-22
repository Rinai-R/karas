import type { GroupSide } from '../../../shared/workspace-layout/workspace-layout-command-types'

const timing = { duration: 180, easing: 'cubic-bezier(0.23, 1, 0.32, 1)' }
const entrances = {
  right: { clipPath: 'inset(0 80% 0 0)', transform: 'translateX(-4px)' },
  left: { clipPath: 'inset(0 0 0 80%)', transform: 'translateX(4px)' },
  down: { clipPath: 'inset(0 0 80%)', transform: 'translateY(-4px)' },
  up: { clipPath: 'inset(80% 0 0)', transform: 'translateY(4px)' }
}

const running = new WeakMap<HTMLElement, Animation[]>()

function play(element: HTMLElement, animations: Animation[]): void {
  for (const previous of running.get(element) ?? []) {
    previous.cancel()
  }
  running.set(element, animations)
  const clear = (): void => {
    if (running.get(element) === animations) {
      running.delete(element)
    }
  }
  animations[0].onfinish = clear
  animations[0].oncancel = clear
}

/** Animate only the new pixels. The terminal grid and anchor geometry are final before paint. */
export function animateSplit(pane: HTMLElement, divider: HTMLElement, overlay?: HTMLElement): void {
  const view = pane.ownerDocument.defaultView
  if (
    !view ||
    !pane.animate ||
    !pane.isConnected ||
    view.matchMedia('(prefers-reduced-motion: reduce)').matches ||
    pane.ownerDocument.documentElement.hasAttribute('data-reduce-effects') ||
    pane.closest('[data-pane-zoomed], [data-worktree-surface-hidden]')
  ) {
    return
  }
  const vertical = divider.classList.contains('is-vertical')
  const first = pane.nextElementSibling === divider
  const side: GroupSide = vertical ? (first ? 'left' : 'right') : first ? 'up' : 'down'
  const entry = entrances[side]
  const gutter = divider.classList.contains('is-gutter')
  const reveal = (element: HTMLElement, anchored: boolean): void => {
    // Translating an anchor would also move its independently retained host.
    const from = anchored
      ? { clipPath: entry.clipPath, opacity: 0.55 }
      : { ...entry, opacity: 0.55 }
    play(element, [
      element.animate([from, { clipPath: 'inset(0)' }], { ...timing, id: `split-${side}` })
    ])
  }
  // The pane is also the geometry anchor for a separately mounted title bar.
  const content = gutter ? pane : pane.querySelector<HTMLElement>(':scope > .xterm-container')
  if (content) {
    reveal(content, gutter)
  }
  if (overlay) {
    reveal(overlay, false)
  }
  const line = gutter ? divider.querySelector<HTMLElement>('.panel-drag-handle-band') : divider
  if (!line) {
    return
  }
  const grow = vertical ? 'scaleY(0.25)' : 'scaleX(0.25)'
  const full = vertical ? 'scaleY(1)' : 'scaleX(1)'
  play(divider, [
    line.animate([{ transform: grow }, { transform: full }], {
      ...timing,
      id: 'split-line',
      composite: 'add',
      pseudoElement: gutter ? '::before' : '::after'
    }),
    divider.animate([{ opacity: 0 }, { opacity: 0.32, offset: 0.6 }, { opacity: 0 }], {
      ...timing,
      id: 'split-highlight',
      pseudoElement: gutter ? '::after' : '::before'
    })
  ])
}
