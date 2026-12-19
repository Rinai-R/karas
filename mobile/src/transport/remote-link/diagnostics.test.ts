import { afterEach, expect, it, vi } from 'vitest'
import { createConnectionLogStore } from '../../diagnostics/connection/connection-log-buffer'
import { mobileRemoteDiagnostics } from './diagnostics'

afterEach(() => {
  vi.useRealTimers()
})

it('retains the initial loss and full outage across cascaded closes and failed redials', () => {
  vi.useFakeTimers()
  const store = createConnectionLogStore()
  const log = mobileRemoteDiagnostics((entry) => store.append('phone', entry))
  log({ event: 'link', state: 'connected', path: 'turn' })
  log({
    event: 'channel',
    state: 'closed',
    reason: 'ice-failed',
    bufferedAmount: 17,
    elapsedMs: 5000
  })
  log({ event: 'link', state: 'closed', reason: 'remote-close' })
  log({ event: 'control', state: 'closed', reason: 'control-lost' })
  vi.advanceTimersByTime(5000)
  log({ event: 'control', state: 'ready' })
  log({ event: 'link', state: 'closed', reason: 'negotiation-failed' })
  vi.advanceTimersByTime(2500)
  log({ event: 'link', state: 'connected', path: 'relay', elapsedMs: 1100 })
  const entries = store.get('phone')
  expect(entries[1]).toMatchObject({
    level: 'warn',
    path: 'turn',
    message: 'remote.channel closed ice-failed',
    detail: expect.stringContaining('bufferedAmount=17')
  })
  expect(entries[2]?.message).toBe('remote.link closed ice-failed')
  expect(entries[5]?.message).toBe('remote.link closed negotiation-failed')
  expect(entries.at(-1)).toMatchObject({
    path: 'remote-relay',
    detail: expect.stringContaining('reconnectMs=7500')
  })
})
