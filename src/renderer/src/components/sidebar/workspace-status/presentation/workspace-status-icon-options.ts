import type React from 'react'
import {
  Ban,
  Circle,
  CircleAlert,
  CircleDashed,
  CircleDot,
  CircleEllipsis,
  CirclePause,
  CirclePlay,
  Flag,
  Timer
} from 'lucide-react'
import {
  ConductorDoneIcon,
  ConductorProgressIcon,
  ConductorReviewIcon
} from './workspace-status-icons'

export const workspaceStatusIcons = new Map<string, React.ComponentType<{ className?: string }>>([
  ['circle', Circle],
  ['circle-dot', CircleDot],
  ['circle-progress', ConductorProgressIcon],
  ['circle-dashed', CircleDashed],
  ['circle-ellipsis', CircleEllipsis],
  ['git-pull-request', ConductorReviewIcon],
  ['timer', Timer],
  ['flag', Flag],
  ['circle-alert', CircleAlert],
  ['circle-pause', CirclePause],
  ['circle-play', CirclePlay],
  ['circle-check', ConductorDoneIcon],
  ['ban', Ban],
  ['conductor-done', ConductorDoneIcon],
  ['conductor-review', ConductorReviewIcon],
  ['conductor-progress', ConductorProgressIcon]
])
