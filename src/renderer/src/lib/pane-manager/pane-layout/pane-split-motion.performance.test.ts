// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { replayTerminalLayout } from '@/components/terminal-pane/layout/terminal-layout-replay'
import {
  expectGroupSplit,
  takeGroupSplit,
  watchGroupSplits
} from '@/runtime/workspace-layout/intents/group-split-motion'
import { animateSplit } from '../../split-motion'
import { PaneManager } from '../pane-manager'
import { requestPaneSplitMotion } from './pane-split-motion'

// happy-dom has no canvas. Keep the real xterm buffer, pane tree and fit path.
vi.mock('../pane-lifecycle', async (importOriginal) => {
  const actual: object = await importOriginal()
  return { ...actual, openTerminal: () => {} }
})

let manager: PaneManager
let root: HTMLElement
beforeEach(() => {
  vi.stubGlobal('requestAnimationFrame', () => 1)
  vi.stubGlobal('cancelAnimationFrame', () => {})
  root = document.body.appendChild(document.createElement('div'))
  manager = new PaneManager(root, { linkOpenHint: () => '' })
})

afterEach(() => {
  manager.destroy()
  root.remove()
  document.documentElement.removeAttribute('data-reduce-effects')
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function content(pane: HTMLElement): HTMLElement {
  return pane.querySelector<HTMLElement>('.xterm-container')!
}

function frames(animation: Animation): ComputedKeyframe[] {
  if (!(animation.effect instanceof KeyframeEffect)) {
    throw new Error('Missing split keyframes')
  }
  return animation.effect.getKeyframes()
}

it.each([
  ['left', 'translateX(4px)', 'inset(0 0 0 80%)', 'scaleY(0.25)'],
  ['right', 'translateX(-4px)', 'inset(0 80% 0 0)', 'scaleY(0.25)'],
  ['top', 'translateY(4px)', 'inset(80% 0 0)', 'scaleX(0.25)'],
  ['bottom', 'translateY(-4px)', 'inset(0 0 80%)', 'scaleX(0.25)']
] as const)(
  'reveals a pane dropped at the %s edge from the seam',
  (zone, transform, clipPath, line) => {
    const target = manager.createInitialPane()
    const source = manager.splitPane(
      target.id,
      zone === 'left' || zone === 'right' ? 'horizontal' : 'vertical'
    )!
    manager.movePane(source.id, target.id, zone)
    expect(frames(content(source.container).getAnimations()[0])[0]).toMatchObject({
      transform,
      clipPath
    })
    expect(frames(root.querySelector('.pane-divider')!.getAnimations()[0])[0]).toMatchObject({
      transform: line
    })
    expect(content(target.container).getAnimations()).toHaveLength(0)
  }
)

it('does not animate focused replay, unrelated frames, or repeated geometry', () => {
  const first = '11111111-1111-4111-8111-111111111111'
  const second = '22222222-2222-4222-8222-222222222222'
  replayTerminalLayout(
    manager,
    {
      root: {
        type: 'split',
        direction: 'vertical',
        first: { type: 'leaf', leafId: first },
        second: { type: 'leaf', leafId: second }
      },
      activeLeafId: first,
      expandedLeafId: null
    },
    true
  )
  const [source, restored] = manager.getPanes()
  expect(content(restored.container).getAnimations()).toHaveLength(0)
  requestPaneSplitMotion(source.container, 'vertical', 'another-leaf')
  const unrelated = manager.splitPane(source.id, 'vertical')!
  expect(content(unrelated.container).getAnimations()).toHaveLength(0)
  manager.equalizePaneSizes()
  expect(root.querySelector('.pane-divider')!.getAnimations()).toHaveLength(0)
})

it.each(['motion', 'effects'])('lands immediately with reduced %s', (kind) => {
  if (kind === 'effects') {
    document.documentElement.setAttribute('data-reduce-effects', '')
  } else {
    const media = window.matchMedia('(prefers-reduced-motion: reduce)')
    vi.spyOn(media, 'matches', 'get').mockReturnValue(true)
    vi.spyOn(window, 'matchMedia').mockReturnValue(media)
  }
  const source = manager.createInitialPane()
  requestPaneSplitMotion(source.container, 'vertical')
  const pane = manager.splitPane(source.id, 'vertical')!
  expect(content(pane.container).getAnimations()).toHaveLength(0)
  expect(root.querySelector('.pane-divider')!.getAnimations()).toHaveLength(0)
})

it('retires interrupted effects without cancelling a finished or unrelated animation', () => {
  const source = manager.createInitialPane()
  requestPaneSplitMotion(source.container, 'horizontal')
  const pane = manager.splitPane(source.id, 'horizontal')!.container
  const divider = root.querySelector<HTMLElement>('.pane-divider')!
  const previous = content(pane).getAnimations()[0]
  const other = content(pane).animate([{ opacity: 1 }], 1000)
  animateSplit(pane, divider)
  expect(previous.playState).toBe('idle')
  const current = content(pane)
    .getAnimations()
    .find((item) => item !== other)!
  current.finish()
  animateSplit(pane, divider)
  expect(current.playState).toBe('finished')
  expect(other.playState).toBe('running')
})

it('keeps one grid resize even across fits during the reveal and after it ends', () => {
  const source = manager.createInitialPane()
  const grid = { cols: 41, rows: 22 }
  vi.spyOn(source.container, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 410, 440))
  vi.spyOn(source.fitAddon, 'proposeDimensions').mockReturnValue(grid)
  let fits = 0
  let resizes = 0
  source.terminal.onResize(() => resizes++)
  vi.spyOn(source.fitAddon, 'fit').mockImplementation(() => {
    fits++
    source.terminal.resize(grid.cols, grid.rows)
  })
  requestPaneSplitMotion(source.container, 'vertical')
  const pane = manager.splitPane(source.id, 'vertical')!.container
  const entry = content(pane).getAnimations()[0]
  for (const frame of frames(entry)) {
    expect(frame).not.toHaveProperty('width')
    expect(frame).not.toHaveProperty('height')
    expect(frame).not.toHaveProperty('flex')
    expect(String(frame.transform)).not.toMatch(/scale/)
  }
  manager.fitAllPanes()
  entry.currentTime = 90
  manager.fitAllPanes()
  entry.finish()
  manager.fitAllPanes()
  expect({ fits, resizes }).toEqual({ fits: 1, resizes: 1 })
})

it('accepts only the requested new group or moved tab once and drops intents on workspace switch', () => {
  const stop = watchGroupSplits('project')
  expectGroupSplit('project', { tabId: 'tab' })
  expect(takeGroupSplit('project', 'unrelated', [])).toBe(false)
  expect(takeGroupSplit('project', 'added', ['tab'])).toBe(true)
  expect(takeGroupSplit('project', 'added', ['tab'])).toBe(false)
  expectGroupSplit('project', { groupId: 'landing' })
  stop()
  const stopAgain = watchGroupSplits('project')
  expect(takeGroupSplit('project', 'landing', [])).toBe(false)
  stopAgain()
})
