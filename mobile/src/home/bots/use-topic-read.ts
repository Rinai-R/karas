import { useEffect, useRef, useState } from 'react'
import { AppState } from 'react-native'
import { HOST_REFRESH_FALLBACK_MS } from '../../worktree/execution-hosts/host-worktree-refresh'
import type { TopicClient } from './topic-operations'

/** Topics have no change stream. Only poll a visible, connected workspace and serialize reads. */
export function useTopicRead<T>(
  client: TopicClient | null,
  load: (
    client: TopicClient,
    previous: T | undefined,
    signal: AbortSignal,
    refresh: boolean
  ) => Promise<T>,
  poll: (value: T) => boolean
) {
  const [value, setValue] = useState<T>()
  const last = useRef<T | undefined>(undefined)
  const [failed, setFailed] = useState(false)
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    if (!client) {
      return
    }
    const controller = new AbortController()
    const { signal } = controller
    let timer: ReturnType<typeof setTimeout> | undefined
    let reading = false
    async function read(refresh: boolean) {
      if (!client || reading || signal.aborted) {
        return
      }
      clearTimeout(timer)
      reading = true
      try {
        const next = await load(client, last.current, signal, refresh)
        if (signal.aborted) {
          return
        }
        last.current = next
        setValue(next)
        setFailed(false)
        if (poll(next)) {
          timer = setTimeout(() => {
            if (AppState.currentState === 'active') {
              void read(false)
            }
          }, HOST_REFRESH_FALLBACK_MS)
        }
      } catch {
        if (!signal.aborted) {
          setFailed(true)
        }
      } finally {
        reading = false
      }
    }
    void read(true)
    const subscription = AppState.addEventListener('change', (state) => {
      if (state === 'active') {
        void read(true)
      }
    })
    return () => {
      controller.abort()
      clearTimeout(timer)
      subscription.remove()
    }
  }, [client, load, poll, attempt])
  return { value, failed, refresh: () => setAttempt((n) => n + 1) }
}
