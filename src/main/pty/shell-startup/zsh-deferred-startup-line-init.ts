// Stock zshrc can replace line-init after user config clears the prompt-hook array.
export const ZSH_DEFERRED_LINE_INIT_BLOCK = `__karas_deferred_line_init() {
  builtin emulate -L zsh
  if [[ "\${CONTEXT-}" != start ]]; then
    (( \${+widgets[__karas_saved_line_init]} )) && zle __karas_saved_line_init "$@"
    return 0
  fi
  (( \${+functions[__karas_deferred_init]} )) || return 0
  local __karas_direct_line_init=0
  [[ "\${widgets[zle-line-init]:-}" == user:__karas_deferred_line_init ]] && __karas_direct_line_init=1
  __karas_deferred_init
  if (( __karas_direct_line_init && \${+widgets[zle-line-init]} )); then
    zle zle-line-init "$@"
  elif [[ "\${widgets[zle-line-init]:-}" == user:__karas_prompt_mark ]]; then
    local __karas_prev_line_init_fn=""
    __karas_prompt_mark "$@"
  fi
}
# Run after user prompt hooks without copying their function metadata.
__karas_deferred_sched_init() {
  local __karas_prompt_status=$?
  builtin emulate -L zsh
  (( \${+functions[__karas_deferred_init]} )) && __karas_deferred_init
  builtin unset __karas_deferred_sched_armed
  (( \${+functions[__karas_deferred_sched_init]} )) && builtin unfunction __karas_deferred_sched_init
  return $__karas_prompt_status
}
__karas_arm_deferred_line_init() {
  builtin emulate -L zsh
  if [[ "\${widgets[zle-line-init]:-}" != user:__karas_deferred_line_init ]]; then
    if (( \${+widgets[zle-line-init]} )); then
      zle -A zle-line-init __karas_saved_line_init
    fi
    zle -N zle-line-init __karas_deferred_line_init
  fi
  if (( ! $+__karas_deferred_sched_armed )) && builtin zmodload -F zsh/sched b:sched 2>/dev/null; then
    builtin sched +0 __karas_deferred_sched_init && builtin typeset -g __karas_deferred_sched_armed=1
  fi
}`

// Restore the prior widget before the readiness hook captures it.
export const ZSH_DEFERRED_LINE_INIT_RETIRE_BLOCK = `  if (( \${+widgets[__karas_saved_line_init]} )); then
    if [[ "\${widgets[zle-line-init]:-}" == user:__karas_deferred_line_init ]]; then
      zle -A __karas_saved_line_init zle-line-init
    fi
    zle -D __karas_saved_line_init
  elif [[ "\${widgets[zle-line-init]:-}" == user:__karas_deferred_line_init ]]; then
    zle -D zle-line-init
  fi`

// Why: plugins can copy a call to line-init into their own body; its guard makes it inert after startup.
export const ZSH_DEFERRED_LINE_INIT_CLEANUP_BLOCK = `  if (( ! $+__karas_deferred_sched_armed && \${+functions[__karas_deferred_sched_init]} )); then
    builtin unfunction __karas_deferred_sched_init
  fi`
