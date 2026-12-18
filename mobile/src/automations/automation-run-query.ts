import { defineHostQuery } from '../query/host-query'
import { automationRunRead, automationRunsRead } from './automation-operations'
import type { MobileAutomationRun } from './automation-reply-schema'
import type { AutomationRunScope } from './use-automation-runs'

export type AutomationRunRecord = {
  run?: MobileAutomationRun
  scope: AutomationRunScope
  unavailable: boolean
}

// A tap seeds this query with the displayed preview, including its owner fence. Only IDs enter the URL.
export const automationRunQuery = defineHostQuery<
  { automationId: string; runId: string },
  AutomationRunRecord
>({
  family: 'automation.run',
  staleTime: 0,
  refetchOnWindowFocus: true,
  signal: { events: ['automationsChanged'] },
  fetch: async (client, _target, input, previous) => {
    const scope = previous?.scope ?? null
    const reply = await automationRunRead.request(client, {
      ...input,
      ...scope,
      limit: 30
    })
    const { run } = automationRunRead.interpret(reply)
    // Older hosts ignore runId and return a list. Never substitute the latest run for the requested one.
    const match = (candidate: MobileAutomationRun) =>
      candidate.id === input.runId && candidate.automationId === input.automationId
    if (run && match(run)) {
      return { run, scope, unavailable: false }
    }
    const page =
      !run && reply.ok && reply.result && typeof reply.result === 'object' && 'runs' in reply.result
        ? automationRunsRead.interpret(reply)
        : undefined
    const listed = page?.runs.find(match)
    return {
      run: listed ?? previous?.run,
      scope,
      unavailable: !listed && !page?.nextCursor && !page?.unreadableRuns
    }
  }
})
