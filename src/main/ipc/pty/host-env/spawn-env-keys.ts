import { KARAS_AGENT_SESSION_ID_ENV } from '../../../../shared/agent-session/lifecycle/launch/agent-session-caller-env'
import { CLAUDE_HOOK_PLUGIN_DIR_ENV } from '../../../../shared/agent-hook-listener/providers/claude/claude-hook-plugin'
import { KARAS_STRUCTURED_SESSION_ENV } from '../../../../shared/agent-launch/environment/structured-session-marker'
import {
  KARAS_SCRUB_SAFE_LAUNCH_ENV,
  KARAS_SCRUB_SAFE_PANE_ENV
} from '../../../../shared/agent-hook-listener/transport/agent-hook-scrub-safe-env'

export const AGENT_HOOK_RUNTIME_ENV_KEYS = [
  'KARAS_AGENT_HOOK_PORT',
  'KARAS_AGENT_HOOK_TOKEN',
  'KARAS_AGENT_HOOK_ENV',
  'KARAS_AGENT_HOOK_VERSION',
  'KARAS_AGENT_HOOK_TRANSPORT',
  'KARAS_AGENT_HOOK_ENDPOINT',
  CLAUDE_HOOK_PLUGIN_DIR_ENV,
  // Remove the reverted inherited path still present in older PTYs (#2778).
  'KARAS_CLAUDE_AGENT_STATUS_SETTINGS'
] as const

export const AGENT_PANE_HOOK_ENV_KEYS = [
  'KARAS_PANE_KEY',
  'KARAS_TAB_ID',
  'KARAS_WORKTREE_ID',
  'KARAS_AGENT_LAUNCH_TOKEN',
  KARAS_SCRUB_SAFE_PANE_ENV,
  KARAS_SCRUB_SAFE_LAUNCH_ENV,
  ...AGENT_HOOK_RUNTIME_ENV_KEYS
] as const

// Inherited structured-session IDs would make every pane claim the parent orchestration caller.
export const KARAS_AGENT_SESSION_CALLER_ENV_KEYS = [
  KARAS_AGENT_SESSION_ID_ENV,
  KARAS_STRUCTURED_SESSION_ENV
] as const
