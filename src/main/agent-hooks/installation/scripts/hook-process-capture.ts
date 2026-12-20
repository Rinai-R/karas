/** Capture before Karas inserts its managed-script shell. */
export const HOOK_PARENT_CAPTURE = 'KARAS_HOOK_AGENT_PID="${PPID:-}"; export KARAS_HOOK_AGENT_PID; '

const DARWIN_PS_CAPTURE = [
  '    karas_agent_cmdline=$(exec /bin/ps -p "$karas_agent_pid" -o ppid=,args= 2>/dev/null)',
  '    karas_agent_cmdline=${karas_agent_cmdline#"${karas_agent_cmdline%%[! ]*}"}',
  '    karas_agent_ppid=${karas_agent_cmdline%% *}',
  '    karas_agent_cmdline=${karas_agent_cmdline#* }',
  '    karas_agent_cmdline=${karas_agent_cmdline#"${karas_agent_cmdline%%[! ]*}"}',
  // Match the shell on argv[0] only: an agent's prompt in its args can quote this wrapper.
  '    case "${karas_agent_cmdline%% *}" in sh|*/sh|dash|*/dash|bash|*/bash|zsh|*/zsh)',
  '      case "$karas_agent_cmdline" in *KARAS_HOOK_AGENT_PID=*)',
  '        case "$karas_agent_ppid" in ""|0|1|*[!0-9]*) ;; *) karas_agent_pid=$karas_agent_ppid ;; esac ;; esac ;; esac',
  // Match the host probe's timezone when comparing local-time lstart strings.
  '    karas_agent_start=$(TZ=UTC0 LC_ALL=C exec /bin/ps -p "$karas_agent_pid" -o lstart= 2>/dev/null)',
  '    karas_agent_start=${karas_agent_start#"${karas_agent_start%%[! ]*}"}',
  '    karas_agent_start=${karas_agent_start%"${karas_agent_start##*[! ]}"}',
  '    [ -z "$karas_agent_start" ] || karas_agent_process="{\\"pid\\":$karas_agent_pid,\\"platform\\":\\"darwin\\",\\"startTime\\":\\"$karas_agent_start\\"}"'
]

/** Linux reads /proc; macOS needs ps. With `reuseOnToolEvents`, a tool event (`karas_hook_tool_event`, set by
 *  the hook script) takes the pane's last ps answer for the same PID and launch; every other event asks ps
 *  again (Claude sends SessionStart first and Antigravity sends PreInvocation first), so a reused PID never
 *  inherits an old answer. Needs `buildPosixHookMetadataCacheLines` first. */
export function buildHookProcessCapture(
  options: { reuseOnToolEvents?: boolean; createCacheFile?: boolean } = {}
): string[] {
  const writeGuard = options.createCacheFile
    ? '[ -z "$karas_agent_cache" ] || { [ ! -f "$karas_agent_cache" ] && [ -z "$karas_agent_record" ]; }'
    : '[ ! -f "$karas_agent_cache" ]'
  const darwin = options.reuseOnToolEvents
    ? [
        '    karas_agent_cache= karas_agent_cached= karas_agent_header= karas_agent_key="$karas_agent_pid ${#KARAS_AGENT_LAUNCH_TOKEN}:${KARAS_AGENT_LAUNCH_TOKEN:-}"',
        // The pane's header cache file holds the record as its second line.
        '    if karas_hook_cache_file; then',
        '      karas_agent_cache=$karas_hook_cache_path',
        '      karas_hook_cache_read',
        '      karas_agent_header=$karas_hook_cache_line karas_agent_cached=$karas_hook_cache_agent',
        '    fi',
        `    case "\${karas_hook_tool_event:-}:$karas_agent_cached" in "1:$karas_agent_key {\\"pid\\":$karas_agent_pid,\\"platform\\":\\"darwin\\",\\"startTime\\":\\""?*'"}') karas_agent_process=\${karas_agent_cached#"$karas_agent_key "} ;; esac`,
        '    if [ -z "$karas_agent_process" ]; then',
        ...DARWIN_PS_CAPTURE.map((line) => `  ${line}`),
        // Only the hook's own caller (an unwrapped shell's PID is new on every run), and never over another
        // live agent sharing the pane, which would evict it on every switch.
        '      karas_agent_owner=${karas_agent_cached%% *}',
        '      case "$karas_agent_owner" in ""|*[!0-9]*|"$karas_agent_pid") ;; *) ! kill -0 "$karas_agent_owner" 2>/dev/null || karas_agent_cache= ;; esac',
        // A failed ps empties the record, so a later tool event can't reuse another process's answer.
        '      karas_agent_record=${karas_agent_process:+"$karas_agent_key $karas_agent_process"}',
        `      ${writeGuard} || [ "$karas_agent_pid" != "\${KARAS_HOOK_AGENT_PID:-}" ] || [ "$karas_agent_cached" = "$karas_agent_record" ] || karas_hook_cache_write "$karas_agent_cache" "$karas_agent_header" "$karas_agent_record"`,
        '    fi'
      ]
    : DARWIN_PS_CAPTURE
  return [
    'karas_agent_process= karas_agent_pid="${KARAS_HOOK_AGENT_PID:-}"',
    // Field 2 after the command name is ppid; field 20 is the start time in clock ticks since boot.
    'karas_agent_stat_fields() { karas_agent_ppid=${2-}; karas_agent_start=${20-}; }',
    '[ -z "${KARAS_PANE_KEY:-}" ] || case "$karas_agent_pid" in ""|*[!0-9]*) ;; *)',
    '  if [ -r "/proc/$karas_agent_pid/stat" ]; then',
    '    karas_agent_stat= karas_agent_line= karas_agent_boot= karas_agent_start= karas_agent_ppid= karas_agent_cmdline=',
    // Read to EOF: a command name may contain a newline, and the strip below takes the last ") ".
    '    while IFS= read -r karas_agent_line || [ -n "$karas_agent_line" ]; do karas_agent_stat="$karas_agent_stat$karas_agent_line "; karas_agent_line=; done 2>/dev/null < "/proc/$karas_agent_pid/stat"',
    '    karas_agent_stat_fields ${karas_agent_stat##*) }',
    // agy runs hooks via `sh -c`; a shell that forks for it leaves $PPID on that short-lived wrapper.
    '    case "${karas_agent_stat%%) *}" in *" (sh"|*" (dash"|*" (bash"|*" (zsh")',
    '      while IFS= read -r karas_agent_line || [ -n "$karas_agent_line" ]; do karas_agent_cmdline="$karas_agent_cmdline$karas_agent_line "; karas_agent_line=; done 2>/dev/null < "/proc/$karas_agent_pid/cmdline"',
    '      case "$karas_agent_cmdline" in *KARAS_HOOK_AGENT_PID=*)',
    '        case "$karas_agent_ppid" in ""|0|1|*[!0-9]*) ;; *)',
    '          if [ -r "/proc/$karas_agent_ppid/stat" ]; then',
    '            karas_agent_pid=$karas_agent_ppid karas_agent_stat= karas_agent_line= karas_agent_start=',
    '            while IFS= read -r karas_agent_line || [ -n "$karas_agent_line" ]; do karas_agent_stat="$karas_agent_stat$karas_agent_line "; karas_agent_line=; done 2>/dev/null < "/proc/$karas_agent_pid/stat"',
    '            karas_agent_stat_fields ${karas_agent_stat##*) }',
    '          fi ;; esac ;; esac ;; esac',
    '    IFS= read -r karas_agent_boot 2>/dev/null < /proc/sys/kernel/random/boot_id',
    '    case "$karas_agent_start" in ""|*[!0-9]*) ;; *)',
    '      [ -z "$karas_agent_boot" ] || karas_agent_process="{\\"pid\\":$karas_agent_pid,\\"platform\\":\\"linux\\",\\"startTime\\":\\"$karas_agent_boot:$karas_agent_start\\"}" ;; esac',
    // Bash sets OSTYPE on macOS; other shells still ask uname.
    '  elif case "${OSTYPE-}" in darwin*) ;; *) [ "$(uname -s 2>/dev/null)" = Darwin ] ;; esac; then',
    ...darwin,
    '  fi ;;',
    'esac',
    ...buildHookTmuxPaneCapture()
  ]
}

/** A tmux pane's own server, socket and pane id: a hook from inside tmux names a conversation its
 *  server, not the Karas pane, keeps alive; also a lookup hint for the host's attachment check. */
export function buildHookTmuxPaneCapture(): string[] {
  return [
    'karas_tmux_pane=',
    'case "${TMUX_PANE:-}" in %[0-9]*) [ -z "${TMUX:-}" ] || karas_tmux_pane="$TMUX_PANE ${TMUX%,*,*}" ;; esac',
    '[ "$karas_tmux_pane" != "${KARAS_INHERITED_TMUX:-}" ] || karas_tmux_pane='
  ]
}
