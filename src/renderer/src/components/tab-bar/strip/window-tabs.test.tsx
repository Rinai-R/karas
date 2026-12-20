// @vitest-environment happy-dom
import { DndContext } from '@dnd-kit/core'
import { useState } from 'react'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeAll, expect, it, vi } from 'vitest'
import SortableTab from '../terminal-tabs/SortableTab'
import { TabStripTooltipProvider } from './TabStripTooltipProvider'

beforeAll(async () => {
  await import('../terminal-tabs/SortableTabContextMenu')
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

function Tabs({
  close,
  initialPinned = null
}: {
  close: (id: string) => void
  initialPinned?: string | null
}) {
  const [active, activate] = useState('one')
  const [pinned, pin] = useState(initialPinned)
  return (
    <DndContext>
      <TabStripTooltipProvider>
        {['one', 'two'].map((id, index) => (
          <SortableTab
            key={id}
            tab={{ id, worktreeId: 'wt', title: id, color: null, customTitle: null }}
            unifiedTabId={id}
            groupId="group"
            agent={null}
            tabCount={2}
            hasTabsToLeft={index === 1}
            hasTabsToRight={index === 0}
            isActive={active === id}
            isPinned={pinned === id}
            isExpanded={false}
            onActivate={activate}
            onClose={close}
            onTogglePin={() => pin(pinned === id ? null : id)}
            onCloseOthers={vi.fn()}
            onCloseToLeft={vi.fn()}
            onCloseToRight={vi.fn()}
            onSetCustomTitle={vi.fn()}
            onSetTabColor={vi.fn()}
            onToggleExpand={vi.fn()}
            dragData={{
              kind: 'tab',
              worktreeId: 'wt',
              groupId: 'group',
              unifiedTabId: id,
              visibleTabId: id,
              tabType: 'terminal',
              label: id
            }}
          />
        ))}
      </TabStripTooltipProvider>
    </DndContext>
  )
}

function tab(title: string): HTMLElement {
  return screen.getByText(title).closest<HTMLElement>('[data-tab-id]')!
}

it('switches only on a click release, ignoring drags and cancelled presses', () => {
  vi.stubGlobal('api', { ui: {} })
  render(<Tabs close={vi.fn()} />)
  fireEvent.pointerDown(tab('two'), { button: 0, clientX: 10 })
  fireEvent.pointerUp(window, { clientX: 64 })
  expect(tab('one').getAttribute('aria-current')).toBe('page')
  fireEvent.pointerDown(tab('two'), { button: 0 })
  fireEvent.pointerCancel(window)
  fireEvent.pointerUp(window)
  expect(tab('one').getAttribute('aria-current')).toBe('page')
  fireEvent.pointerDown(tab('two'), { button: 0 })
  expect(tab('one').getAttribute('aria-current')).toBe('page')
  fireEvent.pointerUp(window)
  expect(tab('two').getAttribute('aria-current')).toBe('page')
  expect(tab('one').hasAttribute('aria-current')).toBe(false)
})

it.each(['Enter', ' '])('activates on %j without stealing the close button’s key', (key) => {
  vi.stubGlobal('api', { ui: {} })
  const close = vi.fn()
  render(<Tabs close={close} />)
  fireEvent.keyDown(tab('two'), { key })
  const button = screen.getByRole('button', { name: 'Close tab one' })
  expect(fireEvent.keyDown(button, { key })).toBe(true)
  fireEvent.click(button)
  expect(close.mock.calls).toEqual([['one']])
  expect(tab('two').getAttribute('aria-current')).toBe('page')
})

it('guards pinned tabs from middle click but still routes explicit close requests', async () => {
  vi.stubGlobal('api', { ui: {} })
  const close = vi.fn()
  render(<Tabs close={close} />)
  fireEvent.contextMenu(tab('two'))
  fireEvent.click(await screen.findByRole('menuitem', { name: 'Pin Tab' }))
  expect(tab('two').getAttribute('data-pinned')).toBe('true')
  for (const title of ['two', 'one']) {
    fireEvent(tab(title), new MouseEvent('auxclick', { button: 1, bubbles: true }))
  }
  expect(close.mock.calls).toEqual([['one']])
  fireEvent.click(screen.getByRole('button', { name: 'Close tab two' }))
  expect(close.mock.calls).toEqual([['one'], ['two']])
})

it('routes menu Close to the pinned tab without activating it', async () => {
  vi.stubGlobal('api', { ui: {} })
  const close = vi.fn()
  render(<Tabs close={close} initialPinned="two" />)
  fireEvent.contextMenu(tab('two'))
  await screen.findByRole('menuitem', { name: 'Unpin Tab' })
  fireEvent.click(screen.getByText('Close', { exact: true }))
  expect(close.mock.calls).toEqual([['two']])
  expect(tab('one').getAttribute('aria-current')).toBe('page')
})
