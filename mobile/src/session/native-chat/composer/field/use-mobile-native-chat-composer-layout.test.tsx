import { createRef, useLayoutEffect } from 'react'
import type { TextInputInstance } from 'react-native'
import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { afterEach, expect, it } from 'vitest'
import type { MobileNativeChatSessionOptionPickersProps } from '../../input/session-options/MobileNativeChatSessionOptionPickers'
import {
  useMobileNativeChatComposerLayout,
  type MobileNativeChatComposerLayout
} from './use-mobile-native-chat-composer-layout'

const options: MobileNativeChatSessionOptionPickersProps = {
  isWorking: false,
  controller: {
    pendingId: null,
    snapshot: [
      {
        id: 'model',
        category: 'model',
        label: 'Model',
        kind: {
          type: 'select',
          currentValue: 'a',
          choices: [
            { value: 'a', label: 'A' },
            { value: 'b', label: 'B' }
          ]
        },
        valueSource: 'applied',
        transport: 'agent-session',
        settable: true
      }
    ],
    setOption: async () => true,
    invokeAction: async () => true,
    recordCommand: () => {}
  }
}
const fieldRef = createRef<TextInputInstance>()
let tree: ReactTestRenderer | undefined
let layout: MobileNativeChatComposerLayout
function Harness({
  sessionOptions = options,
  idle = true
}: {
  sessionOptions?: MobileNativeChatSessionOptionPickersProps | null
  idle?: boolean
}) {
  const current = useMobileNativeChatComposerLayout({
    draftScopeKey: 'composer-layout',
    fieldRef,
    sessionOptions,
    idle,
    hasChips: false
  })
  useLayoutEffect(() => {
    layout = current
  })
  return null
}

afterEach(() => {
  act(() => tree?.unmount())
  tree = undefined
})

it('keeps the empty field compact across focus, picker dismissal and a late model response', () => {
  act(() => {
    tree = create(<Harness />)
  })
  act(() => layout.fieldFocusProps.onFocus())
  expect(layout.collapsed).toBe(true)
  expect(layout.showOptions).toBe(true)
  expect(layout.picker.presentation).toBeNull()
  act(() => layout.picker.onDrawerOpen('model'))
  expect(layout.picker.presentation).toEqual({ page: 'model', refocus: true })
  const pending = layout.picker
  act(() => layout.fieldFocusProps.onBlur())
  act(() => layout.picker.onNavigate(null))
  act(() => pending.onNavigate('model'))
  expect(layout.picker.presentation?.page).toBeNull()
  act(() => layout.picker.onDrawerAfterClose())
  act(() => layout.fieldFocusProps.onFocus())
  expect(layout.collapsed).toBe(true)
  expect(layout.picker.presentation).toBeNull()
  act(() => tree?.update(<Harness idle={false} />))
  expect(layout.collapsed).toBe(false)
  expect(layout.picker.presentation).toBeNull()
})

it('exposes model controls before typing and consumes each explicit host request once', () => {
  act(() => {
    tree = create(<Harness />)
  })
  expect(layout.showOptions).toBe(true)
  const requested = {
    ...options,
    controller: { ...options.controller, optionPickerRequest: { id: 'model', sequence: 1 } }
  }
  act(() => tree?.update(<Harness sessionOptions={requested} />))
  expect(layout.picker.presentation).toEqual({ page: 'model', refocus: false })
  act(() => layout.picker.onNavigate(null))
  act(() => layout.picker.onDrawerAfterClose())
  act(() => layout.fieldFocusProps.onFocus())
  expect(layout.picker.presentation).toBeNull()
  act(() => tree?.update(<Harness sessionOptions={null} />))
  expect(layout.showOptions).toBe(false)
})
