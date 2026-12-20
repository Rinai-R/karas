import { buildPosixFormHookPostCommand } from '../agent-hooks/installation/scripts/hook-post-command'
import { KARAS_AGENT_HOOKS_DISABLED_ENV } from '../../shared/agent-hook-listener/transport/agent-hook-suppression-env'
import { buildPosixScrubSafeEnvRestoreLines } from '../../shared/agent-hook-listener/transport/agent-hook-scrub-safe-env'
import { buildWindowsAgentHookPostCommand } from '../agent-hooks/installation/commands/windows-agent-hook-post-command'
import {
  WINDOWS_HOOK_ENDPOINT_LOAD_COMMAND,
  buildPosixHookPayloadCapture,
  buildPosixHookSpoolLines,
  buildWindowsHookEnvironmentGuardLines
} from '../agent-hooks/installation/scripts/hook-stdin-contract'

export type CommandCodeManagedScriptTarget = 'local' | 'posix'

export function buildCommandCodeManagedScript(
  target: CommandCodeManagedScriptTarget = 'local'
): string {
  if (target === 'local' && process.platform === 'win32') {
    return [
      '@echo off',
      'setlocal DisableDelayedExpansion',
      `if "%${KARAS_AGENT_HOOKS_DISABLED_ENV}%"=="1" exit /b 0`,
      // The pane may still carry a port and token from before Karas restarted.
      WINDOWS_HOOK_ENDPOINT_LOAD_COMMAND,
      'if "%KARAS_AGENT_HOOK_TOKEN%"=="" if not "%KARAS_AGENT_HOOK_PORT%"=="" call :sourceEndpointByPort',
      ...buildWindowsHookEnvironmentGuardLines(),
      buildWindowsAgentHookPostCommand('command-code'),
      'exit /b 0',
      ':sourceEndpointByPort',
      'if not defined APPDATA exit /b 0',
      // CALL reparses arguments, so pass paths through variables and read the port without a child cmd.
      'set "KARAS_COMMAND_CODE_ENDPOINT_DIR=%APPDATA%\\karas-dev\\agent-hooks"',
      'call :scanEndpointDir',
      // Per-worktree profiles live one level down; FOR /R needs a literal root.
      'if not defined KARAS_AGENT_HOOK_TOKEN if exist "%APPDATA%\\karas-dev-wt" for /d %%D in ("%APPDATA%\\karas-dev-wt\\*") do (',
      '  set "KARAS_COMMAND_CODE_ENDPOINT_DIR=%%~fD\\agent-hooks"',
      '  call :scanEndpointDir',
      ')',
      'set "KARAS_COMMAND_CODE_ENDPOINT_DIR=%APPDATA%\\karas\\agent-hooks"',
      'call :scanEndpointDir',
      'exit /b 0',
      ':scanEndpointDir',
      'if defined KARAS_AGENT_HOOK_TOKEN exit /b 0',
      'if exist "%KARAS_COMMAND_CODE_ENDPOINT_DIR%" for /r "%KARAS_COMMAND_CODE_ENDPOINT_DIR%" %%F in (endpoint.cmd) do if exist "%%~fF" (',
      '  set "KARAS_COMMAND_CODE_ENDPOINT_FILE=%%~fF"',
      // A candidate can be locked or disappear between enumeration and FOR /F.
      '  call :maybeSourceEndpoint 2>nul',
      ')',
      'exit /b 0',
      ':maybeSourceEndpoint',
      'if defined KARAS_AGENT_HOOK_TOKEN exit /b 0',
      'for /f "usebackq tokens=1,* delims==" %%K in ("%KARAS_COMMAND_CODE_ENDPOINT_FILE%") do if "%%K"=="set KARAS_AGENT_HOOK_PORT" if "%%L"=="%KARAS_AGENT_HOOK_PORT%" call "%%KARAS_COMMAND_CODE_ENDPOINT_FILE%%" 2>nul',
      'exit /b 0',
      ''
    ].join('\r\n')
  }

  return [
    '#!/bin/sh',
    // Command Code strips TOKEN-named variables from hook env; pane identity survives.
    ...buildPosixScrubSafeEnvRestoreLines(),
    ...buildPosixHookPayloadCapture(),
    `if [ "\${${KARAS_AGENT_HOOKS_DISABLED_ENV}:-}" = 1 ]; then exit 0; fi`,
    ...buildPosixHookSpoolLines('command-code'),
    '__karas_read_ancestor_var() {',
    '  __karas_name="$1"',
    '  __karas_pid="${PPID:-}"',
    '  while [ -n "$__karas_pid" ] && [ "$__karas_pid" != "0" ] && [ "$__karas_pid" != "1" ]; do',
    '    __karas_env=""',
    '    if [ -r "/proc/$__karas_pid/environ" ]; then',
    '      __karas_env=$(tr "\\000" "\\n" < "/proc/$__karas_pid/environ" 2>/dev/null)',
    '    fi',
    '    if [ -z "$__karas_env" ]; then',
    '      __karas_env=$(ps eww -p "$__karas_pid" -o command= 2>/dev/null | tr " " "\\n")',
    '    fi',
    // A scrubbed hook may recover identity, but must never cross a background launch.
    `    if printf '%s\\n' "$__karas_env" | grep -qx '${KARAS_AGENT_HOOKS_DISABLED_ENV}=1'; then return 1; fi`,
    '    __karas_value=$(printf "%s\\n" "$__karas_env" | sed -n "s/^${__karas_name}=//p" | head -n 1)',
    '    if [ -n "$__karas_value" ]; then',
    '      printf "%s\\n" "$__karas_value"',
    '      return 0',
    '    fi',
    '    __karas_pid=$(ps -o ppid= -p "$__karas_pid" 2>/dev/null | tr -d " ")',
    '  done',
    '  return 1',
    '}',
    '__karas_fill_token_from_ancestor() {',
    '  __karas_value=$(__karas_read_ancestor_var KARAS_AGENT_HOOK_TOKEN) || return 0',
    '  [ -n "$__karas_value" ] && export "KARAS_AGENT_HOOK_TOKEN=$__karas_value"',
    '}',
    '__karas_endpoint_value() {',
    '  __karas_endpoint_name="$1"',
    '  __karas_endpoint_path="$2"',
    '  sed -n "s/^${__karas_endpoint_name}=//p" "$__karas_endpoint_path" 2>/dev/null | head -n 1',
    '}',
    '__karas_fill_from_endpoint_file() {',
    '  __karas_endpoint_path="$1"',
    '  [ -r "$__karas_endpoint_path" ] || return 0',
    '  __karas_endpoint_port=$(__karas_endpoint_value KARAS_AGENT_HOOK_PORT "$__karas_endpoint_path")',
    '  if [ -n "${KARAS_AGENT_HOOK_PORT:-}" ] && [ -n "$__karas_endpoint_port" ] && [ "$__karas_endpoint_port" != "$KARAS_AGENT_HOOK_PORT" ]; then',
    '    if [ "$__karas_endpoint_path" = "${KARAS_AGENT_HOOK_ENDPOINT:-}" ]; then KARAS_AGENT_HOOK_ENDPOINT=; fi',
    '    return 0',
    '  fi',
    '  for __karas_endpoint_name in KARAS_AGENT_HOOK_PORT KARAS_AGENT_HOOK_TOKEN KARAS_AGENT_HOOK_ENV KARAS_AGENT_HOOK_VERSION; do',
    '    eval "__karas_current=\\${$__karas_endpoint_name:-}"',
    '    [ -z "$__karas_current" ] || continue',
    '    __karas_endpoint_value=$(__karas_endpoint_value "$__karas_endpoint_name" "$__karas_endpoint_path")',
    '    [ -n "$__karas_endpoint_value" ] && export "$__karas_endpoint_name=$__karas_endpoint_value"',
    '  done',
    '}',
    'if [ -n "$KARAS_AGENT_HOOK_ENDPOINT" ] && [ -r "$KARAS_AGENT_HOOK_ENDPOINT" ]; then',
    '  __karas_fill_from_endpoint_file "$KARAS_AGENT_HOOK_ENDPOINT"',
    'fi',
    '# Recover stripped token metadata by matching the preserved loopback port.',
    'if [ -z "$KARAS_AGENT_HOOK_TOKEN" ] && [ -n "$KARAS_AGENT_HOOK_PORT" ]; then',
    '  for endpoint in \\',
    '    "$HOME/Library/Application Support/karas-dev/agent-hooks"/*/endpoint.env \\',
    '    "$HOME/Library/Application Support/karas-dev/agent-hooks/endpoint.env" \\',
    '    "${XDG_CONFIG_HOME:-$HOME/.config}/karas-dev/agent-hooks"/*/endpoint.env \\',
    '    "${XDG_CONFIG_HOME:-$HOME/.config}/karas-dev/agent-hooks/endpoint.env" \\',
    '    "$HOME/Library/Application Support/karas-dev-wt"/*/agent-hooks/*/endpoint.env \\',
    '    "${XDG_CONFIG_HOME:-$HOME/.config}/karas-dev-wt"/*/agent-hooks/*/endpoint.env \\',
    '    "$HOME/Library/Application Support/karas/agent-hooks/endpoint.env" \\',
    '    "${XDG_CONFIG_HOME:-$HOME/.config}/karas/agent-hooks/endpoint.env"; do',
    '    [ -r "$endpoint" ] || continue',
    '    endpoint_port=$(sed -n "s/^KARAS_AGENT_HOOK_PORT=//p" "$endpoint" | head -n 1)',
    '    if [ "$endpoint_port" = "$KARAS_AGENT_HOOK_PORT" ]; then',
    '      __karas_fill_from_endpoint_file "$endpoint"',
    '      KARAS_AGENT_HOOK_ENDPOINT="$endpoint"',
    '      break',
    '    fi',
    '  done',
    'fi',
    // Last resort for hosts without an endpoint file: read only the token from the parent TUI.
    'if [ -z "$KARAS_AGENT_HOOK_TOKEN" ] && [ -n "$KARAS_PANE_KEY" ] && [ -n "$KARAS_AGENT_HOOK_PORT" ]; then',
    '  KARAS_AGENT_HOOK_ENDPOINT=',
    '  __karas_fill_token_from_ancestor',
    'fi',
    'if [ -z "$KARAS_AGENT_HOOK_PORT" ] || [ -z "$KARAS_AGENT_HOOK_TOKEN" ] || [ -z "$KARAS_PANE_KEY" ]; then',
    '  spool_hook_event',
    '  exit 0',
    'fi',
    // Bound stalled posts and keep payloads and tokens off curl argv.
    ...buildPosixFormHookPostCommand({
      pathname: '/hook/command-code',
      includeLaunchToken: true,
      dataUrlencodeFields: [
        'paneKey=${KARAS_PANE_KEY}',
        'tabId=${KARAS_TAB_ID}',
        'worktreeId=${KARAS_WORKTREE_ID}',
        'env=${KARAS_AGENT_HOOK_ENV}',
        'version=${KARAS_AGENT_HOOK_VERSION}'
      ],
      suffix: ' >/dev/null 2>&1 || spool_hook_event'
    }),
    'exit 0',
    ''
  ].join('\n')
}
