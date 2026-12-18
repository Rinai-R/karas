import { useCallback } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { normalizeExecutionHostId } from '../../../src/shared/execution-host/execution-host'
import { useRouteHandoff } from '../navigation/route-handoff'
import { hostQueryKey } from '../query/host-query-key'
import type { MobileAutomationRun } from './automation-reply-schema'
import { automationRunQuery, type AutomationRunRecord } from './automation-run-query'
import type { AutomationRunScope } from './use-automation-runs'
import {
  hostStackRouteHref,
  type HostStackRouteHref,
  type HostStackRouteTarget
} from '../navigation/host-stack-navigation'
import { useOpenHostStackRoute } from '../navigation/use-open-host-stack-route'

export type AutomationsPageOptions = {
  create?: boolean
  automation?: string
  server?: string
  run?: MobileAutomationRun
  scope?: AutomationRunScope
}
export type OpenMobileAutomations = (hostId: string, options?: AutomationsPageOptions) => void

function automationsPageRoute(
  hostId: string,
  options: AutomationsPageOptions = {}
): HostStackRouteTarget {
  return {
    name: '[hostId]/automations',
    params: {
      hostId,
      ...(options.create ? { new: '1' } : {}),
      ...(options.automation ? { automation: options.automation } : {}),
      ...(options.run ? { automation: options.run.automationId, run: options.run.id } : {}),
      ...(options.server ? { server: options.server } : {})
    }
  }
}

export function automationsPageHref(
  hostId: string,
  options?: AutomationsPageOptions
): HostStackRouteHref {
  return hostStackRouteHref(automationsPageRoute(hostId, options))
}

export function useOpenMobileAutomations(): OpenMobileAutomations {
  const openHostStackRoute = useOpenHostStackRoute()
  const router = useRouteHandoff()
  const queries = useQueryClient()
  return useCallback(
    (hostId, options) => {
      if (!options?.run) {
        openHostStackRoute(hostId, automationsPageRoute(hostId, options))
        return
      }
      const { run } = options
      const target = {
        exec: options.server ? (normalizeExecutionHostId(options.server) ?? 'local') : 'local'
      } as const
      const input = { automationId: run.automationId, runId: run.id }
      queries.setQueryData<AutomationRunRecord>(
        hostQueryKey(hostId, automationRunQuery.family, target, input),
        { run, scope: options.scope ?? null, unavailable: false }
      )
      // Push even inside the automation route, so Back returns to the task at its scroll position.
      router.push(automationsPageHref(hostId, options))
    },
    [openHostStackRoute, router, queries]
  )
}
