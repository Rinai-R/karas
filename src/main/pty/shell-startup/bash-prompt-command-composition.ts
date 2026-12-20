export const BASH_PROMPT_COMMAND_COMPOSITION_BLOCK = `# Finish bash-preexec's deferred install now; composing PROMPT_COMMAND would strand its install string.
# Not under function tracing: there Karas's chained DEBUG trap fires preexec during prompt hooks, pairing the wrong command.
# Not for a multi-element PROMPT_COMMAND before bash 5.1: the install rewrites only element 0, so preexec reports the later elements.
if [[ -n "\${__bp_install_string:-}" && -z "\${__bp_enable_subshells:-}" && ! -o functrace && "\${PROMPT_COMMAND[*]:-}" == *"$__bp_install_string"* ]] &&
  ! shopt -q extdebug &&
  { [[ "\${!PROMPT_COMMAND[*]}" == 0 ]] || (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); }; then
  # Its recursion guards skip the install's precmd run (the first prompt runs it) and keep this rcfile out of preexec.
  __bp_inside_precmd=1 __bp_inside_preexec=1
  eval "$__bp_install_string"
  __bp_preexec_interactive_mode=""
  __bp_inside_precmd=0 __bp_inside_preexec=0
fi
__karas_normalize_prompt_command_part() {
  local __karas_value="$1" __karas_output_name="$2" __karas_character __karas_chunk
  local __karas_value_length=\${#1} __karas_suffix_length=0 __karas_backslash_length=0
  local __karas_output_length __karas_scan_start
  while (( __karas_value_length - __karas_suffix_length >= 1024 )); do
    __karas_scan_start=$(( __karas_value_length - __karas_suffix_length - 1024 ))
    __karas_chunk="\${__karas_value:__karas_scan_start:1024}"
    case "$__karas_chunk" in
      *[!$' \\t\\n;']*) break ;;
      *) __karas_suffix_length=$(( __karas_suffix_length + 1024 )) ;;
    esac
  done
  while (( __karas_suffix_length < __karas_value_length )); do
    __karas_character="\${__karas_value: -__karas_suffix_length - 1:1}"
    case "$__karas_character" in
      ' '|$'\\t'|$'\\n'|';') __karas_suffix_length=$(( __karas_suffix_length + 1 )) ;;
      *) break ;;
    esac
  done
  __karas_output_length=$(( \${#__karas_value} - __karas_suffix_length ))
  while (( __karas_output_length - __karas_backslash_length >= 1024 )); do
    __karas_scan_start=$(( __karas_output_length - __karas_backslash_length - 1024 ))
    __karas_chunk="\${__karas_value:__karas_scan_start:1024}"
    case "$__karas_chunk" in
      *[!\\\\]*) break ;;
      *) __karas_backslash_length=$(( __karas_backslash_length + 1024 )) ;;
    esac
  done
  while (( __karas_backslash_length < __karas_output_length )); do
    __karas_character="\${__karas_value:__karas_output_length - __karas_backslash_length - 1:1}"
    [[ "$__karas_character" == '\\' ]] || break
    __karas_backslash_length=$(( __karas_backslash_length + 1 ))
  done
  # Preserve the first separator when an odd backslash run escapes it.
  if (( __karas_suffix_length > 0 && __karas_backslash_length % 2 == 1 )); then
    __karas_suffix_length=$(( __karas_suffix_length - 1 ))
    __karas_backslash_length=0
  fi
  __karas_output_length=$(( \${#__karas_value} - __karas_suffix_length ))
  __karas_value="\${__karas_value:0:__karas_output_length}"
  # Bash 4.4-5.0 scalar prompt evaluation preserves an odd terminal backslash.
  if (( __karas_suffix_length == 0 && ((BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4) || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] == 0)) && __karas_backslash_length % 2 == 1 )); then
    __karas_value="$__karas_value\\\\"
  fi
  printf -v "$__karas_output_name" '%s' "$__karas_value"
}
__karas_restore_prompt_status() {
  return "$1"
}
__karas_update_user_debug_trap() {
  local __karas_debug_trap_spec="$1" __karas_unchanged_debug_trap_spec="$2"
  local __karas_debug_trap_command
  [[ "$__karas_debug_trap_spec" != "$__karas_unchanged_debug_trap_spec" ]] || return 0
  [[ "$__karas_debug_trap_spec" != "trap -- '__karas_osc133_preexec' DEBUG" ]] || return 0
  if [[ -z "$__karas_debug_trap_spec" ]]; then
    __karas_user_debug_trap=""
    unset __karas_chained_debug_trap
    return 0
  fi
  __karas_debug_trap_command="\${__karas_debug_trap_spec#trap -- }"
  __karas_debug_trap_command="\${__karas_debug_trap_command% DEBUG}"
  eval "__karas_user_debug_trap=$__karas_debug_trap_command"
  unset __karas_chained_debug_trap
}
__karas_run_user_debug_trap() {
  if [[ -n "\${__karas_user_debug_trap:-}" ]]; then
    eval "$__karas_user_debug_trap" || true
  fi
}
__karas_adopt_outer_debug_trap() {
  local __karas_debug_trap_spec="\${__karas_outer_debug_trap_spec:-}"
  unset __karas_outer_debug_trap_spec
  __karas_update_user_debug_trap "$__karas_debug_trap_spec" "trap -- '__karas_osc133_preexec' DEBUG"
}
__karas_run_prompt_command_array() {
  local __karas_exit_code="\${__karas_prompt_status:-$?}" __karas_prompt_part __karas_prompt_index __karas_user_count
  local __karas_suffix_part
  local __karas_final_prompt_command
  local __karas_in_prompt_dispatch=1 __karas_dispatching_user_prompt_command=""
  unset __karas_prompt_status
  __karas_adopt_outer_debug_trap
  trap '__karas_osc133_preexec' DEBUG
  for __karas_prompt_part in "\${__karas_prompt_command_prefix[@]+"\${__karas_prompt_command_prefix[@]}"}"; do
    if (( __karas_exit_code == 0 )); then
      eval "$__karas_prompt_part"
    else
      __karas_restore_prompt_status "$__karas_exit_code" || eval "$__karas_prompt_part"
    fi
  done
  __karas_user_count=0
  for __karas_prompt_part in "\${__karas_prompt_command_array[@]+"\${__karas_prompt_command_array[@]}"}"; do
    __karas_user_count=$(( __karas_user_count + 1 ))
  done
  for (( __karas_prompt_index = 0; __karas_prompt_index + 1 < __karas_user_count; __karas_prompt_index++ )); do
    __karas_prompt_part="\${__karas_prompt_command_array[__karas_prompt_index]}"
    __karas_dispatching_user_prompt_command=1
    if (( __karas_exit_code == 0 )); then
      eval "$__karas_prompt_part"
    else
      __karas_restore_prompt_status "$__karas_exit_code" || eval "$__karas_prompt_part"
    fi
    __karas_dispatching_user_prompt_command=""
  done
  if (( __karas_user_count > 0 )); then
    __karas_prompt_part="\${__karas_prompt_command_array[__karas_user_count - 1]}"
    # Why: keep the final user hook and Karas suffixes in one status-preserving eval.
    __karas_final_prompt_command='eval "$__karas_prompt_part"'
    for __karas_suffix_part in "\${__karas_prompt_command_suffix[@]+"\${__karas_prompt_command_suffix[@]}"}"; do
      __karas_final_prompt_command+=$'\\n'"$__karas_suffix_part"
    done
    __karas_dispatching_user_prompt_command=1
    if (( __karas_exit_code == 0 )); then
      eval "$__karas_final_prompt_command"
    else
      __karas_restore_prompt_status "$__karas_exit_code" || eval "$__karas_final_prompt_command"
    fi
    __karas_dispatching_user_prompt_command=""
  else
    for __karas_prompt_part in "\${__karas_prompt_command_suffix[@]+"\${__karas_prompt_command_suffix[@]}"}"; do
      if (( __karas_exit_code == 0 )); then
        eval "$__karas_prompt_part"
      else
        __karas_restore_prompt_status "$__karas_exit_code" || eval "$__karas_prompt_part"
      fi
    done
  fi
  return "$__karas_exit_code"
}
__karas_finish_legacy_prompt_dispatch() {
  local __karas_suffix_part
  if [[ -n "\${__karas_in_prompt_command:-}" ]]; then
    for __karas_suffix_part in "\${__karas_prompt_command_suffix[@]+"\${__karas_prompt_command_suffix[@]}"}"; do
      eval "$__karas_suffix_part"
    done
  fi
}
__karas_normalize_prompt_command() {
  [[ -z "\${__karas_prompt_command_normalized:-}" ]] || return 0
  local __karas_prompt_part
  local -a __karas_normalized=()
  for __karas_prompt_part in "\${PROMPT_COMMAND[@]+"\${PROMPT_COMMAND[@]}"}"; do
    __karas_normalize_prompt_command_part "$__karas_prompt_part" __karas_prompt_part
    [[ -n "$__karas_prompt_part" ]] && __karas_normalized+=("$__karas_prompt_part")
  done
  __karas_prompt_command_normalized=1
  if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then
    PROMPT_COMMAND=("\${__karas_normalized[@]+"\${__karas_normalized[@]}"}")
  else
    __karas_prompt_command_array=("\${__karas_normalized[@]+"\${__karas_normalized[@]}"}")
    __karas_prompt_command_prefix=()
    __karas_prompt_command_suffix=()
    unset PROMPT_COMMAND
    # Why: PID scope distinguishes legacy prompt dispatch from ordinary user command text.
    __karas_prompt_status_variable="__karas_prompt_status_$$"
    __karas_prompt_status_capture_command="$__karas_prompt_status_variable=\\$?"
    __karas_prompt_status_value="\\\${$__karas_prompt_status_variable}"
    # Why: a changed DEBUG trap misses the capture command, and bash <= 4.3 reverts traps set in functions.
    PROMPT_COMMAND="$__karas_prompt_status_capture_command; __karas_in_legacy_prompt_wrapper=1; __karas_prompt_status=$__karas_prompt_status_value"'; __karas_prompt_had_functrace=""; if [[ -o functrace ]]; then __karas_prompt_had_functrace=1; set +T; fi; __karas_outer_debug_trap_spec="$(trap -p DEBUG)"; [[ -z "$__karas_prompt_had_functrace" ]] || set -T; unset __karas_prompt_had_functrace; __karas_run_prompt_command_array; __karas_finish_legacy_prompt_dispatch; trap __karas_osc133_preexec DEBUG; unset __karas_in_legacy_prompt_wrapper'
  fi
}
__karas_prepend_prompt_command() {
  local command="$1"
  __karas_normalize_prompt_command
  if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then
    PROMPT_COMMAND=("$command" "\${PROMPT_COMMAND[@]+"\${PROMPT_COMMAND[@]}"}")
  else
    __karas_prompt_command_prefix=("$command" "\${__karas_prompt_command_prefix[@]+"\${__karas_prompt_command_prefix[@]}"}")
  fi
}
__karas_append_prompt_command() {
  local command="$1"
  __karas_normalize_prompt_command
  if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then
    PROMPT_COMMAND+=("$command")
  else
    __karas_prompt_command_suffix+=("$command")
  fi
}`
