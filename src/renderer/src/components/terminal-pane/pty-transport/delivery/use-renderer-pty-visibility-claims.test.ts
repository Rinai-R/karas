// @vitest-environment happy-dom
import { cleanup, renderHook } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { useRendererPtyVisibilityClaims } from './use-renderer-pty-visibility-claims'

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

it('reports each visibility change once and releases the last visible owner on unmount', () => {
  const reports: [string, boolean][] = []
  vi.stubGlobal('api', {
    pty: {
      setRendererPtyVisible(id: string, visible: boolean) {
        reports.push([id, visible])
      }
    }
  })
  const terminalManager = {}
  const local = { getPtyId: () => 'local' }
  const remote = { getPtyId: () => 'remote:other' }
  const paneTransportsRef = {
    current: new Map([
      [1, local],
      [2, remote]
    ])
  }
  const { rerender, unmount } = renderHook(
    (rendererVisible: boolean) =>
      useRendererPtyVisibilityClaims({ terminalManager, paneTransportsRef, rendererVisible }),
    { initialProps: true }
  )
  rerender(false)
  rerender(true)
  unmount()
  expect(reports).toEqual([
    ['local', true],
    ['local', false],
    ['local', true],
    ['local', false]
  ])
})
