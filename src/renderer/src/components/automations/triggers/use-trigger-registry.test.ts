// @vitest-environment happy-dom
import { act, cleanup, renderHook } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { TriggerSnapshot } from '../../../../../shared/automations/trigger-management'
import { useTriggerRegistry } from './use-trigger-registry'

const rpc = vi.hoisted(() => vi.fn())
vi.mock('@/runtime/rpc/calls/runtime-rpc-call', () => ({ callRuntimeRpc: rpc }))
afterEach(() => {
  cleanup()
  rpc.mockReset()
})

const id = 'builtin:schedule'
const message = '2 accepted · 1 duplicate'
const delivered: TriggerSnapshot = {
  sources: [],
  bots: [],
  history: [
    {
      id: 1,
      source: id,
      convKey: 'test/live/example',
      count: 2,
      at: 100,
      status: 'delivered',
      detail: null
    }
  ]
}

it.each([true, false])(
  'retains the simulation receipt through delivery refresh (overlap %s)',
  async (overlap) => {
    const { result } = renderHook(() => useTriggerRegistry({}))
    rpc
      .mockResolvedValueOnce({ ...delivered, history: [], result: message })
      .mockResolvedValue(delivered)
    await act(async () => {
      const test = result.current.send({ op: 'test', id, dryRun: false })
      if (overlap) {
        await result.current.send({ op: 'list' }, undefined, true)
      }
      await test
    })
    expect(result.current.result).toEqual({ id, message })
    await act(async () => {
      await result.current.send({ op: 'list' })
    })
    expect(result.current.snapshot?.history[0].status).toBe('delivered')
    expect(result.current.result).toEqual({ id, message })
  }
)
