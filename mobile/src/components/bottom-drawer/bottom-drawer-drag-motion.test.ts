import { expect, it } from 'vitest'
import {
  bottomDrawerDragProgress,
  bottomDrawerOffset,
  shouldDismissBottomDrawer
} from './bottom-drawer-drag-motion'

it('keeps the grabbed position during a rebound and tracks the finger after crossing rest', () => {
  const travel = 450
  const stretched = bottomDrawerOffset(bottomDrawerDragProgress(-40, travel), travel)
  const caught = bottomDrawerDragProgress(0, travel, stretched)
  expect(bottomDrawerOffset(caught, travel)).toBeCloseTo(stretched)
  const reversed = bottomDrawerDragProgress(70, travel, stretched)
  expect(bottomDrawerOffset(reversed, travel)).toBeCloseTo(30)
  const caughtBelow = bottomDrawerDragProgress(-5, travel, 30)
  expect(bottomDrawerOffset(caughtBelow, travel)).toBeCloseTo(25)
  expect(bottomDrawerDragProgress(120, 0)).toBe(1)
  expect(bottomDrawerDragProgress(550, travel)).toBe(0)
})

it('lets a decisive reversal rescue a nearly dismissed sheet', () => {
  expect(shouldDismissBottomDrawer(420, -1100, 500)).toBe(false)
  expect(shouldDismissBottomDrawer(420, 0, 500)).toBe(true)
  expect(shouldDismissBottomDrawer(20, 1100, 500)).toBe(true)
  expect(shouldDismissBottomDrawer(-12, 1100, 500)).toBe(false)
  expect(shouldDismissBottomDrawer(100, 0, 200)).toBe(false)
  expect(shouldDismissBottomDrawer(105, 0, 200)).toBe(true)
  expect(shouldDismissBottomDrawer(202, 0, 800)).toBe(true)
  expect(shouldDismissBottomDrawer(150, 400, 800)).toBe(true)
  expect(shouldDismissBottomDrawer(150, 0, 800)).toBe(false)
})
