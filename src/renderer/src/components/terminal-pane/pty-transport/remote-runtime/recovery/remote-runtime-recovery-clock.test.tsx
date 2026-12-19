// @vitest-environment happy-dom
import { act, cleanup, render } from '@testing-library/react'
import { Profiler } from 'react'
import { afterEach, expect, it, vi } from 'vitest'
import { RemoteRuntimeRecoveryCard } from './RemoteRuntimeRecoveryCard'
import { remoteRuntimeDownForLabel } from './remote-runtime-recovery-copy'

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  vi.useRealTimers()
})

it('shares the recovery clock, parks while hidden and catches up on reveal', () => {
  vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] })
  const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible')
  const downSince = Date.now() - 59_000
  const advance = (ms: number): void => {
    act(() => {
      vi.advanceTimersByTime(ms)
    })
  }
  const setVisibility = (state: DocumentVisibilityState): void => {
    visibility.mockReturnValue(state)
    act(() => {
      document.dispatchEvent(new Event('visibilitychange'))
    })
  }
  let commits = 0
  const { container, unmount } = render(
    <Profiler id="outages" onRender={() => commits++}>
      <RemoteRuntimeRecoveryCard title="A" icon="waiting" downSince={downSince} data={{}} />
      <RemoteRuntimeRecoveryCard title="B" icon="waiting" downSince={downSince} data={{}} />
    </Profiler>
  )
  const visibleTimers = vi.getTimerCount()
  advance(1_000)
  expect(container.textContent).toContain(remoteRuntimeDownForLabel(60_000))
  commits = 0
  for (let second = 0; second < 59; second++) {
    advance(1_000)
  }
  const unchangedCommits = commits
  setVisibility('hidden')
  const hiddenTimers = vi.getTimerCount()
  advance(120_000)
  const parked = container.textContent
  setVisibility('visible')
  expect(container.textContent).toContain(remoteRuntimeDownForLabel(239_000))
  advance(1_000)
  expect(container.textContent).toContain(remoteRuntimeDownForLabel(240_000))
  unmount()
  setVisibility('hidden')
  setVisibility('visible')
  expect({ visibleTimers, unchangedCommits, hiddenTimers }).toEqual({
    visibleTimers: 1,
    unchangedCommits: 0,
    hiddenTimers: 0
  })
  expect(parked).toContain(remoteRuntimeDownForLabel(60_000))
  expect(vi.getTimerCount()).toBe(0)
})
