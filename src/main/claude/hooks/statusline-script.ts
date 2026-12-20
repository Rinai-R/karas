import {
  WINDOWS_CLAUDE_BACKGROUND_JOB_GUARD,
  buildPosixClaudeBackgroundJobGuardLines
} from '../../agent-hooks/installation/scripts/claude-background-job-guard'
import { buildPosixFormHookPostCommand } from '../../agent-hooks/installation/scripts/hook-post-command'
import {
  WINDOWS_HOOK_ENDPOINT_LOAD_COMMAND,
  WINDOWS_HOOK_STDIN_READER
} from '../../agent-hooks/installation/scripts/hook-stdin-contract'
import {
  CLAUDE_STATUSLINE_MIN_POST_INTERVAL_SECONDS,
  CLAUDE_STATUSLINE_PATHNAME
} from '../../../shared/agent-usage/rate-limits/claude-statusline-rate-limits'
import { wrapWindowsDirectCmdHookCommand } from '../../agent-hooks/installation/commands/windows-direct-cmd-hook-command'
import { getManagedCommand } from './hook-settings'

const STATUSLINE_CLEANUP_LABEL = 'karas_statusline_cleanup'
const STATUSLINE_PROBE_LABEL = 'karas_statusline_probe'

// PowerShell needs a bare safe path; unsafe paths keep runtime HOME to avoid per-tick PowerShell spawns.
export function getManagedStatusLineCommand(scriptPath: string): string {
  return (
    (process.platform === 'win32' ? wrapWindowsDirectCmdHookCommand(scriptPath) : null) ??
    getManagedCommand(scriptPath)
  )
}

// Forward live usage without OAuth polling; emit no stdout to preserve the terminal statusline.
export function getManagedStatusLineScript(target: 'local' | 'posix' = 'local'): string {
  if (target === 'local' && process.platform === 'win32') {
    return [
      '@echo off',
      'setlocal DisableDelayedExpansion',
      WINDOWS_CLAUDE_BACKGROUND_JOB_GUARD,
      // Endpoint refresh never sets the pane key, so this guard can precede stdin capture.
      'if "%KARAS_PANE_KEY%"=="" exit /b 0',
      // UUID suffixes and sanitized legacy delimiters keep filenames safe.
      'set "KARAS_STATUSLINE_PANE_ID=%KARAS_PANE_KEY:~-36%"',
      'set "KARAS_STATUSLINE_PANE_ID=%KARAS_STATUSLINE_PANE_ID::=_%"',
      // Buffer before spawning curl; per-pane names avoid same-second %RANDOM% collisions.
      'set "KARAS_STATUSLINE_PAYLOAD_FILE=%TEMP%\\karas-claude-statusline-%KARAS_STATUSLINE_PANE_ID%.tmp"',
      `${WINDOWS_HOOK_STDIN_READER} >"%KARAS_STATUSLINE_PAYLOAD_FILE%" 2>nul`,
      // Builtin throttling avoids findstr and curl spawns on streaming ticks.
      'set "KARAS_STATUSLINE_STAMP_FILE=%TEMP%\\karas-claude-statusline-last-%KARAS_STATUSLINE_PANE_ID%.tmp"',
      'set "KARAS_STATUSLINE_NOW="',
      'set "KARAS_STATUSLINE_TIME=%TIME: =0%"',
      'for /f "tokens=1-3 delims=:.," %%a in ("%KARAS_STATUSLINE_TIME%") do set /a "KARAS_STATUSLINE_NOW=(1%%a %% 100)*3600+(1%%b %% 100)*60+(1%%c %% 100)" 2>nul',
      'set "KARAS_STATUSLINE_LAST="',
      'set "KARAS_STATUSLINE_ELAPSED="',
      'if exist "%KARAS_STATUSLINE_STAMP_FILE%" set /p KARAS_STATUSLINE_LAST=<"%KARAS_STATUSLINE_STAMP_FILE%"',
      'if defined KARAS_STATUSLINE_LAST for /f "delims=0123456789" %%d in ("%KARAS_STATUSLINE_LAST%") do set "KARAS_STATUSLINE_LAST="',
      'if defined KARAS_STATUSLINE_NOW if defined KARAS_STATUSLINE_LAST set /a "KARAS_STATUSLINE_ELAPSED=KARAS_STATUSLINE_NOW-KARAS_STATUSLINE_LAST" 2>nul',
      `if not defined KARAS_STATUSLINE_ELAPSED goto :${STATUSLINE_PROBE_LABEL}`,
      `if %KARAS_STATUSLINE_ELAPSED% GEQ 0 if %KARAS_STATUSLINE_ELAPSED% LSS ${CLAUDE_STATUSLINE_MIN_POST_INTERVAL_SECONDS} goto :${STATUSLINE_CLEANUP_LABEL}`,
      `:${STATUSLINE_PROBE_LABEL}`,
      // Non-subscriber payloads lack rate_limits; skip their endpoint lookup and curl spawn.
      // Escaped quotes match the JSON key, avoiding false matches in paths.
      '"%SystemRoot%\\System32\\findstr.exe" /c:\\"rate_limits\\" "%KARAS_STATUSLINE_PAYLOAD_FILE%" >nul 2>nul',
      `if errorlevel 1 goto :${STATUSLINE_CLEANUP_LABEL}`,
      // Refresh stale endpoint coordinates after Karas restarts, falling back to PTY env.
      WINDOWS_HOOK_ENDPOINT_LOAD_COMMAND,
      `if "%KARAS_AGENT_HOOK_PORT%"=="" goto :${STATUSLINE_CLEANUP_LABEL}`,
      `if "%KARAS_AGENT_HOOK_TOKEN%"=="" goto :${STATUSLINE_CLEANUP_LABEL}`,
      // Stamp only eligible posts so skipped ticks never postpone the next post.
      'if defined KARAS_STATUSLINE_NOW (>"%KARAS_STATUSLINE_STAMP_FILE%" echo %KARAS_STATUSLINE_NOW%)',
      // An always-defined field posts empty configDir when unset, rather than a literal %VAR%.
      'set "KARAS_STATUSLINE_CONFIG_DIR_FIELD=configDir="',
      'if defined CLAUDE_CONFIG_DIR set "KARAS_STATUSLINE_CONFIG_DIR_FIELD=configDir=%CLAUDE_CONFIG_DIR%"',
      'set "KARAS_HOOK_CURL_CFG="',
      'if defined KARAS_AGENT_HOOK_CURL_CONFIG if exist "%KARAS_AGENT_HOOK_CURL_CONFIG%" set "KARAS_HOOK_CURL_CFG=%KARAS_AGENT_HOOK_CURL_CONFIG%"',
      'if defined KARAS_HOOK_CURL_CFG (',
      [
        '  "%SystemRoot%\\System32\\curl.exe" -sS -X POST',
        `"http://127.0.0.1:%KARAS_AGENT_HOOK_PORT%${CLAUDE_STATUSLINE_PATHNAME}"`,
        '--connect-timeout 0.5 --max-time 1.5 --noproxy "127.0.0.1"',
        '-H "Content-Type: application/x-www-form-urlencoded"',
        '-K "%KARAS_HOOK_CURL_CFG%"',
        '--data-urlencode "paneKey=%KARAS_PANE_KEY%"',
        '--data-urlencode "%KARAS_STATUSLINE_CONFIG_DIR_FIELD%"',
        '--data-urlencode "env=%KARAS_AGENT_HOOK_ENV%"',
        '--data-urlencode "version=%KARAS_AGENT_HOOK_VERSION%"',
        '--data-urlencode "payload@%KARAS_STATUSLINE_PAYLOAD_FILE%"',
        '>nul 2>&1'
      ].join(' '),
      ') else (',
      [
        '  "%SystemRoot%\\System32\\curl.exe" -sS -X POST',
        `"http://127.0.0.1:%KARAS_AGENT_HOOK_PORT%${CLAUDE_STATUSLINE_PATHNAME}"`,
        '--connect-timeout 0.5 --max-time 1.5 --noproxy "127.0.0.1"',
        '-H "Content-Type: application/x-www-form-urlencoded"',
        '-H "X-Karas-Agent-Hook-Token: %KARAS_AGENT_HOOK_TOKEN%"',
        '--data-urlencode "paneKey=%KARAS_PANE_KEY%"',
        '--data-urlencode "%KARAS_STATUSLINE_CONFIG_DIR_FIELD%"',
        '--data-urlencode "env=%KARAS_AGENT_HOOK_ENV%"',
        '--data-urlencode "version=%KARAS_AGENT_HOOK_VERSION%"',
        '--data-urlencode "payload@%KARAS_STATUSLINE_PAYLOAD_FILE%"',
        '>nul 2>&1'
      ].join(' '),
      ')',
      `:${STATUSLINE_CLEANUP_LABEL}`,
      'del "%KARAS_STATUSLINE_PAYLOAD_FILE%" >nul 2>nul',
      'exit /b 0',
      ''
    ].join('\r\n')
  }

  return [
    '#!/bin/sh',
    // Builtin capture avoids per-tick cat spawns.
    'payload=',
    'while IFS= read -r karas_statusline_line || [ -n "$karas_statusline_line" ]; do',
    '  payload="${payload}${karas_statusline_line}\n"',
    'done',
    'payload=${payload%?}',
    'if [ -z "$payload" ]; then',
    '  exit 0',
    'fi',
    ...buildPosixClaudeBackgroundJobGuardLines(),
    // Non-subscriber payloads lack rate_limits; avoid spawning curl for them.
    'case "$payload" in',
    '  *\'"rate_limits"\'*) ;;',
    '  *) exit 0 ;;',
    'esac',
    'if [ -n "$KARAS_AGENT_HOOK_ENDPOINT" ] && [ -r "$KARAS_AGENT_HOOK_ENDPOINT" ]; then',
    '  . "$KARAS_AGENT_HOOK_ENDPOINT" 2>/dev/null || :',
    'fi',
    'if [ -z "$KARAS_AGENT_HOOK_PORT" ] || [ -z "$KARAS_AGENT_HOOK_TOKEN" ] || [ -z "$KARAS_PANE_KEY" ]; then',
    '  exit 0',
    'fi',
    // The stable leaf UUID excludes path-unsafe and overlong tab IDs.
    'karas_statusline_pane_id=${KARAS_PANE_KEY##*:}',
    // Legacy numeric leaf IDs were tab-local; include a safe tab ID to isolate their stamps.
    'case "$karas_statusline_pane_id" in',
    "  ''|*[!0-9]*) ;;",
    '  *)',
    '    karas_statusline_tab_id=${KARAS_PANE_KEY%:*}',
    '    case "$karas_statusline_tab_id" in',
    "      ''|*[!A-Za-z0-9._-]*) ;;",
    '      *) karas_statusline_pane_id="${karas_statusline_tab_id}_${karas_statusline_pane_id}" ;;',
    '    esac',
    '    ;;',
    'esac',
    'karas_statusline_stamp="${TMPDIR:-/tmp}/karas-claude-statusline-last-${karas_statusline_pane_id}"',
    // Use the payload clock to avoid per-tick date spawns; fall back if the schema changes.
    'karas_statusline_now=',
    'case "$payload" in',
    '  *\'"total_duration_ms"\'*)',
    '    karas_statusline_duration=${payload#*\'"total_duration_ms"\'}',
    '    karas_statusline_duration=${karas_statusline_duration#*:}',
    '    karas_statusline_duration=${karas_statusline_duration#"${karas_statusline_duration%%[![:space:]]*}"}',
    '    karas_statusline_duration=${karas_statusline_duration%%[!0-9]*}',
    '    case "$karas_statusline_duration" in',
    '      0|[1-9]|[1-9][0-9]*)',
    '        if [ "${#karas_statusline_duration}" -le 15 ]; then',
    '          karas_statusline_now=$((karas_statusline_duration / 1000))',
    '        fi',
    '        ;;',
    '    esac',
    '    ;;',
    'esac',
    'if [ -z "$karas_statusline_now" ]; then',
    '  karas_statusline_now=$(date +%s 2>/dev/null) || karas_statusline_now=',
    'fi',
    // Canonical decimals avoid fatal dash octal errors (008); malformed stamps must fail open.
    'case "$karas_statusline_now" in 0|[1-9]|[1-9][0-9]*) ;; *) karas_statusline_now= ;; esac',
    'if [ -n "$karas_statusline_now" ] && [ -f "$karas_statusline_stamp" ]; then',
    '  karas_statusline_last=',
    '  IFS= read -r karas_statusline_last <"$karas_statusline_stamp" 2>/dev/null || :',
    '  case "$karas_statusline_last" in 0|[1-9]|[1-9][0-9]*) ;; *) karas_statusline_last= ;; esac',
    '  if [ "${#karas_statusline_last}" -gt 15 ]; then karas_statusline_last=; fi',
    '  if [ -n "$karas_statusline_last" ]; then',
    '    karas_statusline_elapsed=$((karas_statusline_now - karas_statusline_last))',
    `    if [ "$karas_statusline_elapsed" -ge 0 ] && [ "$karas_statusline_elapsed" -lt ${CLAUDE_STATUSLINE_MIN_POST_INTERVAL_SECONDS} ]; then`,
    '      exit 0',
    '    fi',
    '  fi',
    'fi',
    'if [ -n "$karas_statusline_now" ]; then',
    '  printf \'%s\' "$karas_statusline_now" >"$karas_statusline_stamp" 2>/dev/null || :',
    'fi',
    ...buildPosixFormHookPostCommand({
      pathname: CLAUDE_STATUSLINE_PATHNAME,
      dataUrlencodeFields: [
        'paneKey=${KARAS_PANE_KEY}',
        'configDir=${CLAUDE_CONFIG_DIR}',
        'env=${KARAS_AGENT_HOOK_ENV}',
        'version=${KARAS_AGENT_HOOK_VERSION}'
      ],
      suffix: ' >/dev/null 2>&1 || true'
    }),
    'exit 0',
    ''
  ].join('\n')
}
