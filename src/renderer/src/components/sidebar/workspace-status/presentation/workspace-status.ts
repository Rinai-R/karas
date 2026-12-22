import type React from 'react'
import { CircleDot } from 'lucide-react'
import type {
  WorkspaceStatus,
  WorkspaceStatusDefinition
} from '../../../../../../shared/worktree/types'
import {
  DEFAULT_WORKSPACE_STATUS_COLOR_ID,
  DEFAULT_WORKSPACE_STATUS_ICON_ID
} from '../../../../../../shared/workspace/status/workspace-statuses'
import { DEFAULT_STATUS_VISUALS } from '../../../../../../shared/workspace/status/workspace-status-defaults'
import { workspaceStatusIcons } from './workspace-status-icon-options'

const colors = [
  {
    id: 'neutral',
    tone: 'text-muted-foreground',
    swatch: 'bg-muted-foreground'
  },
  {
    id: 'blue',
    tone: 'text-blue-600 dark:text-blue-300',
    swatch: 'bg-blue-500'
  },
  {
    id: 'sky',
    tone: 'text-sky-600 dark:text-sky-300',
    swatch: 'bg-sky-500'
  },
  {
    id: 'violet',
    tone: 'text-violet-600 dark:text-violet-300',
    swatch: 'bg-violet-500'
  },
  {
    id: 'amber',
    tone: 'text-amber-700 dark:text-amber-200',
    swatch: 'bg-amber-500'
  },
  {
    id: 'emerald',
    tone: 'text-emerald-700 dark:text-emerald-200',
    swatch: 'bg-emerald-500'
  },
  {
    id: 'rose',
    tone: 'text-rose-600 dark:text-rose-300',
    swatch: 'bg-rose-500'
  },
  {
    id: 'zinc',
    tone: 'text-zinc-600 dark:text-zinc-300',
    swatch: 'bg-zinc-500'
  },
  {
    id: 'conductor-done',
    tone: 'text-[#c7a594]',
    swatch: 'bg-[#c7a594]'
  },
  {
    id: 'conductor-review',
    tone: 'text-[#16a34a]',
    swatch: 'bg-[#16a34a]'
  },
  {
    id: 'conductor-progress',
    tone: 'text-[#d4a300]',
    swatch: 'bg-[#d4a300]'
  }
] as const

export function getWorkspaceStatusVisualMeta(status: WorkspaceStatus | WorkspaceStatusDefinition): {
  tone: string
  swatch: string
  icon: React.ComponentType<{ className?: string }>
} {
  const statusId = typeof status === 'string' ? status : status.id
  const visual = typeof status === 'string' ? DEFAULT_STATUS_VISUALS[status] : status
  const colorId = visual?.color ?? DEFAULT_STATUS_VISUALS[statusId]?.color
  const iconId = visual?.icon ?? DEFAULT_STATUS_VISUALS[statusId]?.icon
  const color =
    colors.find((option) => option.id === (colorId ?? DEFAULT_WORKSPACE_STATUS_COLOR_ID)) ??
    colors[0]
  const icon = workspaceStatusIcons.get(iconId ?? DEFAULT_WORKSPACE_STATUS_ICON_ID) ?? CircleDot
  return { tone: color.tone, swatch: color.swatch, icon }
}
