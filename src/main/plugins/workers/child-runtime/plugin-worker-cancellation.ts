export function createWorkerCancellation() {
  const runningCommands = new Map<number, AbortController>()
  async function withCancelSignal<T>(
    id: number,
    run: (signal: AbortSignal) => Promise<T> | T
  ): Promise<T> {
    const controller = new AbortController()
    runningCommands.set(id, controller)
    try {
      return await run(controller.signal)
    } finally {
      if (runningCommands.get(id) === controller) {
        runningCommands.delete(id)
      }
    }
  }
  return {
    withCancelSignal,
    cancel(id: number) {
      const controller = runningCommands.get(id)
      runningCommands.delete(id)
      controller?.abort()
    },
    cancelAll() {
      for (const controller of runningCommands.values()) {
        controller.abort()
      }
    }
  }
}
