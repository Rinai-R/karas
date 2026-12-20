/** Karas's Claude status hooks as a plugin folder, for a Claude whose config folder Karas never hooked. */
export const CLAUDE_HOOK_PLUGIN_DIR_ENV = 'KARAS_CLAUDE_HOOK_PLUGIN_DIR'

export const CLAUDE_HOOK_PLUGIN_NAME = 'karas-status-hooks'

// Base64 of the fixed `$ProgressPreference='SilentlyContinue'; ` lead every Karas -EncodedCommand hook starts with.
const KARAS_ENCODED_HOOK_LEAD =
  'JABQAHIAbwBnAHIAZQBzAHMAUAByAGUAZgBlAHIAZQBuAGMAZQA9ACcAUwBpAGwAZQBuAHQAbAB5AEMAbwBuAHQAaQBuAHUAZQAnADsA'

/** Matches any Karas-managed hook command in a settings file: script paths with either separator (JSON-escaped), the native .exe, encoded PowerShell. */
export const CLAUDE_MANAGED_HOOK_COMMAND_PATTERN = String.raw`\.karas.{1,2}agent-hooks|karas-agent-hook\.exe|-EncodedCommand ${KARAS_ENCODED_HOOK_LEAD}`
