import { animateSplit } from '../../split-motion'
import type { DropZone } from '../pane-manager-types'

// A frame may arrive after a rejection, workspace switch or remount. Only live gestures own motion.
const splits = new WeakMap<HTMLElement, { vertical: boolean; leafId?: string }>()
const moves = new WeakMap<
  HTMLElement,
  { source: HTMLElement; target: HTMLElement; zone: DropZone }
>()

function remember<T>(map: WeakMap<HTMLElement, T>, key: HTMLElement, intent: T): void {
  map.set(key, intent)
  window.setTimeout(() => {
    if (map.get(key) === intent) {
      map.delete(key)
    }
  }, 2000)
}

export function requestPaneSplitMotion(
  source: HTMLElement,
  direction: 'vertical' | 'horizontal',
  leafId?: string
): void {
  remember(splits, source, { vertical: direction === 'vertical', leafId })
}

export function revealPaneSplit(
  source: HTMLElement,
  pane: HTMLElement,
  divider: HTMLElement
): void {
  const intent = splits.get(source)
  if (!intent || (intent.leafId && intent.leafId !== pane.dataset.leafId)) {
    return
  }
  splits.delete(source)
  if (intent.vertical === divider.classList.contains('is-vertical')) {
    animateSplit(pane, divider)
  }
}

export function requestPaneMoveMotion(
  root: HTMLElement,
  source: HTMLElement,
  target: HTMLElement,
  zone: DropZone
): void {
  remember(moves, root, { source, target, zone })
}

export function revealPaneMove(root: HTMLElement): void {
  const intent = moves.get(root)
  if (!intent) {
    return
  }
  const { source, target, zone } = intent
  const first = zone === 'left' || zone === 'top'
  const divider = first ? source.nextElementSibling : source.previousElementSibling
  if (
    divider instanceof HTMLElement &&
    divider.classList.contains('pane-divider') &&
    divider.classList.contains('is-vertical') === (zone === 'left' || zone === 'right') &&
    (first ? divider.nextElementSibling : divider.previousElementSibling) === target
  ) {
    moves.delete(root)
    animateSplit(source, divider)
  }
}
