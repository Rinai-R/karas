import { vi } from 'vitest'

// Native SVG's generated components import Flow-only native subpaths outside the RN host mocks.
vi.mock('react-native-svg', () => ({
  default: 'Svg',
  Svg: 'Svg',
  Circle: 'Circle',
  Defs: 'Defs',
  Ellipse: 'Ellipse',
  G: 'G',
  LinearGradient: 'LinearGradient',
  Path: 'Path',
  Rect: 'Rect',
  Stop: 'Stop'
}))

// Keep the actual press target and its handlers without initializing Reanimated's native runtime.
vi.mock('react-native-reanimated', () => ({
  default: { View: 'AnimatedView', createAnimatedComponent: (component: unknown) => component },
  cubicBezier: (...points: number[]) => `cubic-bezier(${points.join(', ')})`,
  Easing: { bezier: () => (t: number) => t }
}))

// Node has no system accessibility subscription. Motion-specific suites override this preference.
vi.mock('./src/platform/accessibility/use-reduced-motion', () => ({ useReduceMotion: () => false }))

// The reserved-regions module is iOS-only native code; tests run as a platform without it.
vi.mock('./modules/karas-reserved-regions/src', () => ({ KarasReservedRegions: null }))

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true })
