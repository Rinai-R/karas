import type { AgentHookSource } from '../../../../shared/agent-hook-listener/transport/agent-hook-relay'
import { KARAS_HOOK_RAW_JSON_TRANSPORT } from '../../../../shared/agent-hook-listener/configuration/agent-hook-types'
import { AGENT_HOOK_METADATA_CACHE_DIR } from '../../../../shared/agent-hook-listener/transport/agent-hook-spool'
import {
  escapeCurlConfigValueLines,
  posixCurlCommand,
  resolveCurlFdLine,
  resolveEndpointCurlConfigLines
} from './posix-hook-curl-config'

export {
  buildPosixFormHookPostCommand,
  posixCurlCommand,
  type PosixFormHookPostOptions
} from './posix-hook-curl-config'

const PACK_HOOK_METADATA = `printf '%s\\037%s\\037%s\\037%s\\037%s\\037%s' "$KARAS_PANE_KEY" "$KARAS_TAB_ID" "$KARAS_AGENT_LAUNCH_TOKEN" "$KARAS_WORKTREE_ID" "$KARAS_AGENT_HOOK_ENV" "$KARAS_AGENT_HOOK_VERSION" | base64 | tr -d '\\n'`

/** Defines the pane's file in the endpoint's metadata cache: `karas_hook_cache_file` names it,
 *  `karas_hook_cache_read` reads its two lines (packed header, agent process) and `karas_hook_cache_write`
 *  replaces it; and `karas_hook_pack_metadata`, which reuses the packed header and sibling `.curl` config
 *  while every input matches. */
export function buildPosixHookMetadataCacheLines(): string[] {
  return [
    'karas_hook_cache_file() {',
    '  karas_hook_cache_path=',
    // A stale variable must not create state for an absent Karas installation.
    '  [ -r "${KARAS_AGENT_HOOK_ENDPOINT:-}" ] || return 1',
    '  karas_hook_cache_id=$KARAS_PANE_KEY',
    // Name it like the spool file, which may sit on a Windows drive under WSL.
    '  while :; do case "$karas_hook_cache_id" in *[/:]*) karas_hook_cache_id="${karas_hook_cache_id%%[/:]*}_${karas_hook_cache_id#*[/:]}" ;; *) break ;; esac; done',
    `  karas_hook_cache_path="\${KARAS_AGENT_HOOK_ENDPOINT%/*}/${AGENT_HOOK_METADATA_CACHE_DIR}/pane-$karas_hook_cache_id"`,
    '}',
    // Older scripts read only the first line, and rewrite the file without the second.
    'karas_hook_cache_read() {',
    '  karas_hook_cache_line= karas_hook_cache_agent=',
    '  [ -r "$karas_hook_cache_path" ] || return 0',
    '  { IFS= read -r karas_hook_cache_line; IFS= read -r karas_hook_cache_agent; } 2>/dev/null < "$karas_hook_cache_path"',
    '}',
    'karas_hook_cache_write() {',
    '  [ -d "${1%/*}" ] || mkdir -m 700 "${1%/*}" 2>/dev/null || return 0',
    '  umask 077',
    // Rename so a concurrent event never reads half a line; a failed write must not leave the old lines.
    // `true`, not `:`: a failed redirect on a special builtin exits a POSIX shell.
    `  printf '%s\\n' "$2" \${3:+"$3"} 2>/dev/null > "$1.$$" && mv -f "$1.$$" "$1" 2>/dev/null || { true 2>/dev/null > "$1"; [ ! -e "$1.$$" ] || rm -f "$1.$$" 2>/dev/null; }`,
    '}',
    'karas_hook_meta_curl_write() {',
    '  [ -d "${1%/*}" ] || mkdir -m 700 "${1%/*}" 2>/dev/null || return 1',
    '  umask 077',
    // Keep packed metadata (which embeds launchToken) in an owner-only curl config off argv.
    `  printf 'header = "X-Karas-Agent-Hook-Meta: %s"\\n' "$2" 2>/dev/null > "$1.curl.$$" && mv -f "$1.curl.$$" "$1.curl" 2>/dev/null || { rm -f "$1.curl" "$1.curl.$$" 2>/dev/null; return 1; }`,
    '}',
    'karas_hook_pack_metadata() {',
    // Length prefixes keep different inputs from forming the same key.
    '  karas_hook_meta_key="${#KARAS_PANE_KEY}:$KARAS_PANE_KEY ${#KARAS_TAB_ID}:$KARAS_TAB_ID ${#KARAS_AGENT_LAUNCH_TOKEN}:$KARAS_AGENT_LAUNCH_TOKEN ${#KARAS_WORKTREE_ID}:$KARAS_WORKTREE_ID ${#KARAS_AGENT_HOOK_ENV}:$KARAS_AGENT_HOOK_ENV ${#KARAS_AGENT_HOOK_VERSION}:$KARAS_AGENT_HOOK_VERSION"',
    '  karas_hook_meta_file= karas_hook_meta_curl= karas_hook_cache_agent=',
    '  if karas_hook_cache_file; then',
    '    karas_hook_meta_file=$karas_hook_cache_path',
    '    karas_hook_cache_read',
    '    karas_hook_metadata=${karas_hook_cache_line%% *}',
    '    if [ -n "$karas_hook_metadata" ] && [ "${karas_hook_cache_line#* }" = "$karas_hook_meta_key" ]; then',
    '      karas_hook_meta_curl_line=',
    '      [ ! -r "$karas_hook_meta_file.curl" ] || { IFS= read -r karas_hook_meta_curl_line; } 2>/dev/null < "$karas_hook_meta_file.curl"',
    '      if [ "$karas_hook_meta_curl_line" = "header = \\"X-Karas-Agent-Hook-Meta: $karas_hook_metadata\\"" ] || karas_hook_meta_curl_write "$karas_hook_meta_file" "$karas_hook_metadata"; then',
    '        karas_hook_meta_curl="$karas_hook_meta_file.curl"',
    '      fi',
    '      return 0',
    '    fi',
    '  fi',
    `  karas_hook_metadata=$(${PACK_HOOK_METADATA}) && [ -n "$karas_hook_metadata" ] || return 1`,
    '  if [ -n "$karas_hook_meta_file" ]; then',
    // Write .curl before the cache key so a concurrent hit on the new key never observes an older .curl.
    '    if karas_hook_meta_curl_write "$karas_hook_meta_file" "$karas_hook_metadata"; then',
    '      karas_hook_meta_curl="$karas_hook_meta_file.curl"',
    '    fi',
    '    karas_hook_cache_write "$karas_hook_meta_file" "$karas_hook_metadata $karas_hook_meta_key" "$karas_hook_cache_agent"',
    '  fi',
    '  return 0',
    '}'
  ]
}

type PosixAgentHookPostOptions = {
  curlCommand?: string
  indent?: string
  decisionHeaderVar?: string
  /** Take the header from `buildPosixHookMetadataCacheLines` instead of packing it every event. */
  cachedMetadata?: boolean
  /** Convert -K config paths via wslpath when curlCommand may resolve to Windows curl.exe under WSL. */
  windowsCurlFallback?: boolean
}

export function buildPosixAgentHookPostCommand(
  source: AgentHookSource,
  options: PosixAgentHookPostOptions = {}
): string[] {
  const rawCurlCommand = options.curlCommand ?? 'curl'
  const curlCommand = posixCurlCommand(rawCurlCommand)
  const indent = options.indent ?? '  '
  // Only Claude's and Codex's scripts capture this; the host checks the attachment before trusting it.
  const tmux = source === 'claude' || source === 'codex'
  // Names the decision format the script prints; absent, Karas never waits on plugins.
  const decisionLine = options.decisionHeaderVar
    ? `-H "X-Karas-Hook-Decision: \${${options.decisionHeaderVar}:-}" \\`
    : null
  const url = `"http://127.0.0.1:\${KARAS_AGENT_HOOK_PORT}/hook/${source}"`
  const packMetadata = options.cachedMetadata
    ? ['  karas_hook_pack_metadata && {']
    : [`  karas_hook_metadata=$(${PACK_HOOK_METADATA}) &&`, '  [ -n "$karas_hook_metadata" ] && {']

  const rawJsonInvoke = (
    cfgFlags: readonly string[],
    lineIndent: string,
    prefix = '',
    suffix = ''
  ): string[] => [
    `${lineIndent}${prefix}printf '%s' "$payload" | ${curlCommand} -sS -X POST ${url} \\`,
    `${lineIndent}${indent}--connect-timeout "\${connect_timeout:-0.5}" --max-time "\${max_time:-1.5}" \\`,
    `${lineIndent}${indent}--noproxy "127.0.0.1" \\`,
    ...cfgFlags.map((flag) => `${lineIndent}${indent}${flag} \\`),
    `${lineIndent}${indent}-H "Content-Type: application/json" \\`,
    `${lineIndent}${indent}-H "X-Karas-Agent-Hook-Meta-Encoding: base64" \\`,
    `${lineIndent}${indent}-H "X-Karas-Agent-Process: \${karas_agent_process:-}" \\`,
    ...(tmux ? [`${lineIndent}${indent}-H "X-Karas-Tmux-Pane: \${karas_tmux_pane:-}" \\`] : []),
    ...(decisionLine ? [`${lineIndent}${indent}${decisionLine}`] : []),
    `${lineIndent}${indent}--data-binary @-${suffix}`
  ]

  const formInvoke = (
    cfgFlags: readonly string[],
    lineIndent: string,
    prefix = '',
    suffix = ''
  ): string[] => [
    `${lineIndent}${prefix}printf '%s' "$payload" | ${curlCommand} -sS -X POST ${url} \\`,
    `${lineIndent}${indent}--connect-timeout "\${connect_timeout:-0.5}" --max-time "\${max_time:-1.5}" \\`,
    `${lineIndent}${indent}--noproxy "127.0.0.1" \\`,
    ...cfgFlags.map((flag) => `${lineIndent}${indent}${flag} \\`),
    `${lineIndent}${indent}-H "Content-Type: application/x-www-form-urlencoded" \\`,
    ...(decisionLine ? [`${lineIndent}${indent}${decisionLine}`] : []),
    `${lineIndent}${indent}--data-urlencode "paneKey=\${KARAS_PANE_KEY}" \\`,
    `${lineIndent}${indent}--data-urlencode "tabId=\${KARAS_TAB_ID}" \\`,
    `${lineIndent}${indent}--data-urlencode "worktreeId=\${KARAS_WORKTREE_ID}" \\`,
    `${lineIndent}${indent}--data-urlencode "env=\${KARAS_AGENT_HOOK_ENV}" \\`,
    `${lineIndent}${indent}--data-urlencode "version=\${KARAS_AGENT_HOOK_VERSION}" \\`,
    `${lineIndent}${indent}--data-urlencode "agentProcess=\${karas_agent_process:-}" \\`,
    ...(tmux ? [`${lineIndent}${indent}--data-urlencode "tmuxPane=\${karas_tmux_pane:-}" \\`] : []),
    `${lineIndent}${indent}--data-urlencode "payload@-"${suffix}`
  ]

  const rawJsonWindowsBranch = options.windowsCurlFallback
    ? [
        `    case ${rawCurlCommand} in`,
        '      (*.exe)',
        '        karas_win_tok_cfg= karas_win_meta_cfg= karas_win_tmp_cfg=',
        '        [ -z "$karas_hook_token_cfg" ] || karas_win_tok_cfg=$(wslpath -w "$karas_hook_token_cfg" 2>/dev/null || true)',
        '        [ -z "${karas_hook_meta_curl:-}" ] || [ ! -r "$karas_hook_meta_curl" ] || karas_win_meta_cfg=$(wslpath -w "$karas_hook_meta_curl" 2>/dev/null || true)',
        '        if [ -n "$karas_win_tok_cfg" ] && [ -n "$karas_win_meta_cfg" ]; then',
        ...rawJsonInvoke(['-K "$karas_win_tok_cfg"', '-K "$karas_win_meta_cfg"'], '          '),
        '        else',
        ...escapeCurlConfigValueLines('karas_curl_tok', '"$KARAS_AGENT_HOOK_TOKEN"', '          '),
        '          umask 077',
        '          karas_win_tmp_cfg=$(mktemp "${TMPDIR:-/tmp}/.karas-hook-curl.XXXXXX" 2>/dev/null) &&',
        `          printf 'header = "X-Karas-Agent-Hook-Token: %s"\\nheader = "X-Karas-Agent-Hook-Meta: %s"\\n' "$karas_curl_tok" "$karas_hook_metadata" > "$karas_win_tmp_cfg" 2>/dev/null &&`,
        '          karas_win_tmp_path=$(wslpath -w "$karas_win_tmp_cfg" 2>/dev/null) &&',
        ...rawJsonInvoke(['-K "$karas_win_tmp_path"'], '          '),
        '          karas_win_rc=$?',
        '          [ -z "$karas_win_tmp_cfg" ] || rm -f "$karas_win_tmp_cfg" 2>/dev/null || :',
        '          (exit "$karas_win_rc")',
        '        fi',
        '        ;;',
        '      (*)'
      ]
    : []

  const rawJsonPosixIndent = options.windowsCurlFallback ? '        ' : '    '
  const rawJsonPosixBody = options.cachedMetadata
    ? [
        `${rawJsonPosixIndent}if [ -n "$karas_hook_token_cfg" ] && [ -n "\${karas_hook_meta_curl:-}" ] && [ -r "$karas_hook_meta_curl" ]; then`,
        ...rawJsonInvoke(
          ['-K "$karas_hook_token_cfg"', '-K "$karas_hook_meta_curl"'],
          `${rawJsonPosixIndent}  `
        ),
        `${rawJsonPosixIndent}else`,
        resolveCurlFdLine(`${rawJsonPosixIndent}  `),
        ...escapeCurlConfigValueLines(
          'karas_curl_tok',
          '"$KARAS_AGENT_HOOK_TOKEN"',
          `${rawJsonPosixIndent}  `
        ),
        ...rawJsonInvoke(
          ['-K "$karas_curl_fd"'],
          `${rawJsonPosixIndent}  `,
          `printf 'header = "X-Karas-Agent-Hook-Token: %s"\\nheader = "X-Karas-Agent-Hook-Meta: %s"\\n' "$karas_curl_tok" "$karas_hook_metadata" | { `,
          '; } 3<&0'
        ),
        `${rawJsonPosixIndent}fi`
      ]
    : [
        resolveCurlFdLine(rawJsonPosixIndent),
        ...escapeCurlConfigValueLines(
          'karas_curl_tok',
          '"$KARAS_AGENT_HOOK_TOKEN"',
          rawJsonPosixIndent
        ),
        ...rawJsonInvoke(
          ['-K "$karas_curl_fd"'],
          rawJsonPosixIndent,
          `printf 'header = "X-Karas-Agent-Hook-Token: %s"\\nheader = "X-Karas-Agent-Hook-Meta: %s"\\n' "$karas_curl_tok" "$karas_hook_metadata" | { `,
          '; } 3<&0'
        )
      ]

  const formWindowsBranch = options.windowsCurlFallback
    ? [
        `  case ${rawCurlCommand} in`,
        '    (*.exe)',
        ...escapeCurlConfigValueLines('karas_curl_tok', '"$KARAS_AGENT_HOOK_TOKEN"', '      '),
        ...escapeCurlConfigValueLines(
          'karas_curl_launch',
          '"${KARAS_AGENT_LAUNCH_TOKEN:-}"',
          '      '
        ),
        '      umask 077',
        '      karas_win_tmp_cfg=$(mktemp "${TMPDIR:-/tmp}/.karas-hook-curl.XXXXXX" 2>/dev/null) &&',
        `      printf 'header = "X-Karas-Agent-Hook-Token: %s"\\ndata-urlencode = "launchToken=%s"\\n' "$karas_curl_tok" "$karas_curl_launch" > "$karas_win_tmp_cfg" 2>/dev/null &&`,
        '      karas_win_tmp_path=$(wslpath -w "$karas_win_tmp_cfg" 2>/dev/null) &&',
        ...formInvoke(['-K "$karas_win_tmp_path"'], '      '),
        '      karas_win_rc=$?',
        '      [ -z "$karas_win_tmp_cfg" ] || rm -f "$karas_win_tmp_cfg" 2>/dev/null || :',
        '      (exit "$karas_win_rc")',
        '      ;;',
        '    (*)'
      ]
    : []

  const formPosixIndent = options.windowsCurlFallback ? '      ' : '  '
  const formPosixBody = [
    resolveCurlFdLine(formPosixIndent),
    ...escapeCurlConfigValueLines('karas_curl_tok', '"$KARAS_AGENT_HOOK_TOKEN"', formPosixIndent),
    ...escapeCurlConfigValueLines(
      'karas_curl_launch',
      '"${KARAS_AGENT_LAUNCH_TOKEN:-}"',
      formPosixIndent
    ),
    ...formInvoke(
      ['-K "$karas_curl_fd"'],
      formPosixIndent,
      `printf 'header = "X-Karas-Agent-Hook-Token: %s"\\ndata-urlencode = "launchToken=%s"\\n' "$karas_curl_tok" "$karas_curl_launch" | { `,
      '; } 3<&0'
    )
  ]

  return [
    `if [ "\${KARAS_AGENT_HOOK_TRANSPORT:-}" = "${KARAS_HOOK_RAW_JSON_TRANSPORT}" ] && command -v base64 >/dev/null 2>&1 && command -v tr >/dev/null 2>&1; then`,
    ...packMetadata,
    ...(options.cachedMetadata || options.windowsCurlFallback
      ? resolveEndpointCurlConfigLines('    ')
      : []),
    ...rawJsonWindowsBranch,
    ...rawJsonPosixBody,
    ...(options.windowsCurlFallback ? ['        ;;', '    esac'] : []),
    '  }',
    'else',
    ...formWindowsBranch,
    ...formPosixBody,
    ...(options.windowsCurlFallback ? ['      ;;', '  esac'] : []),
    'fi'
  ]
}
