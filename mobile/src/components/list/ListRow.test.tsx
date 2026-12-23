import { createElement } from 'react'
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { applyMobileColorScheme } from '../../theme/mobile-theme'
import { ListRow } from './ListRow'

vi.mock('react-native', () => ({
  View: 'View',
  Text: 'Text',
  Pressable: 'Pressable',
  Platform: { OS: 'ios', select: (o: Record<string, unknown>) => o.ios },
  StyleSheet: { create: (styles: unknown) => styles, hairlineWidth: 1 }
}))
vi.mock('../MotionPressable', () => ({
  MotionPressable: ({ children, ...props }: { children?: React.ReactNode }) =>
    createElement('Pressable', props, children)
}))
vi.mock('../../theme/use-mobile-color-scheme', () => ({
  useMobileColorScheme: () => 'dark',
  useMobileColors: () => applyMobileColorScheme('dark')
}))
vi.mock('../../lib/haptics', () => ({
  triggerSelection: vi.fn(),
  triggerMediumImpact: vi.fn()
}))

function flattenStyle(style: unknown): Record<string, unknown> {
  if (!style || typeof style !== 'object') {
    return {}
  }
  if (Array.isArray(style)) {
    return Object.assign({}, ...style.map(flattenStyle))
  }
  return Object.fromEntries(Object.entries(style))
}

function isHost(node: ReactTestInstance, type: string): boolean {
  return typeof node.type === 'string' && node.type === type
}

describe('ListRow wrapped trailing values', () => {
  let tree: ReactTestRenderer | null = null

  afterEach(() => {
    act(() => {
      tree?.unmount()
    })
    tree = null
  })

  it('caps width on the icon wrapper instead of the text when valueIcon is present', () => {
    applyMobileColorScheme('dark')
    act(() => {
      tree = create(
        createElement(ListRow, {
          title: 'Direct connection',
          wrapTitle: true,
          value: 'Current',
          valueIcon: createElement('View', { testID: 'check-icon' })
        })
      )
    })
    const valueText = tree!.root.find(
      (node) => isHost(node, 'Text') && node.props.children === 'Current'
    )
    const wrapper = valueText.parent!
    expect(flattenStyle(wrapper.props.style).maxWidth).toBe('45%')
    expect(flattenStyle(valueText.props.style).maxWidth).toBeUndefined()
  })

  it('caps width directly on the text when valueIcon is absent', () => {
    applyMobileColorScheme('dark')
    act(() => {
      tree = create(
        createElement(ListRow, {
          title: 'Direct connection',
          wrapTitle: true,
          value: 'Disconnected'
        })
      )
    })
    const valueText = tree!.root.find(
      (node) => isHost(node, 'Text') && node.props.children === 'Disconnected'
    )
    expect(flattenStyle(valueText.props.style).maxWidth).toBe('45%')
  })
})
