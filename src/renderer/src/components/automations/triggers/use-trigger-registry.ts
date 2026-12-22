import { useCallback, useEffect, useRef, useState } from 'react'
import type {
  TriggerRequest,
  TriggerSnapshot
} from '../../../../../shared/automations/trigger-management'
import { installWindowVisibilityInterval } from '@/lib/window-activity/window-visibility-interval'
import { callRuntimeRpc } from '@/runtime/rpc/calls/runtime-rpc-call'
import { REQUEST_TIMEOUT_MS } from '../hosts/automation-capability-probe'

export type Registry = {
  hostKey?: string
  environmentId?: string
  pairingRevision?: number
}

export function useTriggerRegistry({ hostKey, environmentId, pairingRevision }: Registry) {
  const [snapshot, setSnapshot] = useState<TriggerSnapshot | null>(null)
  const [request, setRequest] = useState<TriggerRequest | null>(null)
  const [failure, setFailure] = useState<{ id?: string; message: string; create: boolean } | null>(
    null
  )
  const [result, setResult] = useState<{ id: string; message: string } | null>(null)
  const pending = useRef<{ signal?: AbortSignal; background: boolean } | null>(null)
  const send = useCallback(
    async (action: TriggerRequest, signal?: AbortSignal, background = false) => {
      // A timer can fire before React cleans up the previous polling effect.
      const previous = pending.current
      if (
        signal?.aborted ||
        (previous && !previous.signal?.aborted && (background || !previous.background))
      ) {
        return undefined
      }
      const current = { signal, background }
      pending.current = current
      if (!background) {
        setRequest(action)
        setFailure(null)
        if (action.op !== 'list') {
          setResult(null)
        }
      }
      const id = 'id' in action ? action.id : undefined
      let next: TriggerSnapshot | undefined
      try {
        next = await callRuntimeRpc<TriggerSnapshot>(
          environmentId ? { kind: 'environment', environmentId } : { kind: 'local' },
          'automation.triggers',
          action,
          {
            timeoutMs: REQUEST_TIMEOUT_MS,
            expectedEnvironmentPairingRevision: pairingRevision,
            signal,
            background
          }
        )
      } catch (error) {
        if (!signal?.aborted && pending.current === current) {
          setFailure({
            id,
            message: error instanceof Error ? error.message : String(error),
            create: action.op === 'create'
          })
        }
      }
      if (pending.current !== current) {
        return undefined
      }
      pending.current = null
      if (!background && !signal?.aborted) {
        setRequest(null)
      }
      if (!next || signal?.aborted) {
        return undefined
      }
      setSnapshot(next)
      if (id && next.result) {
        setResult({ id, message: next.result })
      }
      return next
    },
    [environmentId, pairingRevision]
  )

  useEffect(() => {
    if (!hostKey) {
      return
    }
    const controller = new AbortController()
    void send({ op: 'list' }, controller.signal)
    return () => controller.abort()
  }, [hostKey, send])

  // Keep the visibility interval mounted across snapshots. It runs immediately on install.
  const queued = snapshot?.history.some(
    ({ status }) => status === 'pending' || status === 'sending'
  )
  const polling =
    !request && !failure && (queued || snapshot?.sources.some((source) => source.enabled))
  useEffect(() => {
    if (!polling) {
      return
    }
    const controller = new AbortController()
    const run = (): void => void send({ op: 'list' }, controller.signal, true)
    if (queued) {
      const timer = setInterval(run, 1000)
      return () => {
        clearInterval(timer)
        controller.abort()
      }
    }
    const stop = installWindowVisibilityInterval({
      intervalMs: 15000,
      slowWhileUnfocused: true,
      run
    })
    return () => {
      stop()
      controller.abort()
    }
  }, [polling, queued, send])
  return { snapshot, request, send, failure, result }
}
