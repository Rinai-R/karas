import { useCallback, useEffect, useRef, useState } from 'react'
import type {
  RemoteCommand,
  RemoteStatus
} from '../../../../../../shared/remote-runtime/remote-link/desktop'

export type InvokeRemoteLink = (command: RemoteCommand) => Promise<RemoteStatus>
type Pending = Exclude<RemoteCommand['type'], 'status'>

async function executeCommand(
  invoke: InvokeRemoteLink,
  command: RemoteCommand,
  settle: (status: RemoteStatus | null) => void
): Promise<void> {
  let status: RemoteStatus | null = null
  try {
    status = await invoke(command)
  } catch (error) {
    if (!(error instanceof Error)) {
      throw error
    }
  } finally {
    settle(status)
  }
}

export function useMobileRemoteLink(invoke: InvokeRemoteLink) {
  const [status, setStatus] = useState<RemoteStatus | null>(null)
  const [pending, setPending] = useState<Pending | null>(null)
  const [failed, setFailed] = useState(false)
  const sequence = useRef({ value: 0 })
  const inFlight = useRef<RemoteCommand['type'] | null>(null)

  const run = useCallback(
    async (command: RemoteCommand): Promise<void> => {
      const current = inFlight.current
      const cancelling = command.type === 'cancel' && (current === 'confirm' || current === 'start')
      if (current && !cancelling && (current !== 'status' || command.type === 'status')) {
        return
      }
      // A late poll must not restore the QR or connection after cancel or revocation.
      const request = ++sequence.current.value
      inFlight.current = command.type
      if (command.type !== 'status') {
        setPending(command.type)
      }
      await executeCommand(invoke, command, (next) => {
        if (request !== sequence.current.value) {
          return
        }
        if (next) {
          setStatus(next)
        }
        setFailed(next === null)
        inFlight.current = null
        setPending(null)
      })
    },
    [invoke]
  )

  useEffect(() => {
    const active = sequence.current
    const refresh = (): void => {
      if (!document.hidden) {
        void run({ type: 'status' })
      }
    }
    refresh()
    const timer = window.setInterval(refresh, 2_000)
    document.addEventListener('visibilitychange', refresh)
    return () => {
      window.clearInterval(timer)
      document.removeEventListener('visibilitychange', refresh)
      active.value++
      inFlight.current = null
    }
  }, [run])

  return { status, pending, failed, run }
}
