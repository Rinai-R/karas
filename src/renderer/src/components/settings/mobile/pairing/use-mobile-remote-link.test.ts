// @vitest-environment happy-dom
import { act, renderHook } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import type { RemoteStatus } from '../../../../../../shared/remote-runtime/remote-link/desktop'
import { useMobileRemoteLink, type InvokeRemoteLink } from './use-mobile-remote-link'

const server = 'https://pair.example.org'
const idle: RemoteStatus = { state: 'idle', server }
const pairing: RemoteStatus = { state: 'pairing', server, pairingUrl: 'karas://pair/one-use' }

describe('desktop remote pairing', () => {
  it('does not reveal a late one-use link after cancellation', async () => {
    const offer = Promise.withResolvers<RemoteStatus>()
    const invoke: InvokeRemoteLink = async (command) =>
      command.type === 'start' ? offer.promise : idle
    const { result, unmount } = renderHook(() => useMobileRemoteLink(invoke))
    await act(async () => {
      const start = result.current.run({ type: 'start', server })
      await result.current.run({ type: 'cancel' })
      offer.resolve(pairing)
      await start
    })
    expect(result.current.status).toEqual(idle)
    expect(result.current.pending).toBeNull()
    unmount()
  })

  it('allows a new pairing attempt after the desktop request fails', async () => {
    let first = true
    const invoke: InvokeRemoteLink = async (command) => {
      if (command.type === 'status') {
        return idle
      }
      if (first) {
        first = false
        throw new Error('Desktop unavailable')
      }
      return pairing
    }
    const { result, unmount } = renderHook(() => useMobileRemoteLink(invoke))
    await act(() => result.current.run({ type: 'start', server }))
    expect(result.current.failed).toBe(true)
    expect(result.current.pending).toBeNull()
    await act(() => result.current.run({ type: 'start', server }))
    expect(result.current.failed).toBe(false)
    expect(result.current.status).toEqual(pairing)
    unmount()
  })

  it('ignores a delayed poll that would restore a revoked connection', async () => {
    const poll = Promise.withResolvers<RemoteStatus>()
    const invoke: InvokeRemoteLink = async (command) =>
      command.type === 'status' ? poll.promise : idle
    const { result, unmount } = renderHook(() => useMobileRemoteLink(invoke))
    await act(async () => {
      await result.current.run({ type: 'disconnect' })
      poll.resolve({ state: 'connected', path: 'p2p', server })
      await poll.promise
    })
    expect(result.current.status).toEqual(idle)
    unmount()
  })
})
