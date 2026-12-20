import { basename, win32 as pathWin32 } from 'node:path'

export const POSIX_SHELL_STARTUP_COMMAND_ENV = 'KARAS_POSIX_SHELL_STARTUP_COMMAND'

export function supportsPosixShellStartupCommand(shellPath: string): boolean {
  const shellName = pathWin32.basename(basename(shellPath)).toLowerCase()
  return shellName === 'bash' || shellName === 'zsh' || shellName === 'fish'
}

export function getBashStartupCommandPromptBlock(): string {
  return `if [[ \${${POSIX_SHELL_STARTUP_COMMAND_ENV}+present} == present ]]; then
  __karas_remove_startup_command_prompt_hook() {
    local __karas_item
    local -a __karas_remaining=()
    if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then
      for __karas_item in "\${PROMPT_COMMAND[@]+"\${PROMPT_COMMAND[@]}"}"; do
        [[ "$__karas_item" == "__karas_run_startup_command" ]] || __karas_remaining+=("$__karas_item")
      done
      PROMPT_COMMAND=("\${__karas_remaining[@]+"\${__karas_remaining[@]}"}")
    else
      for __karas_item in "\${__karas_prompt_command_suffix[@]+"\${__karas_prompt_command_suffix[@]}"}"; do
        [[ "$__karas_item" == "__karas_run_startup_command" ]] || __karas_remaining+=("$__karas_item")
      done
      __karas_prompt_command_suffix=("\${__karas_remaining[@]+"\${__karas_remaining[@]}"}")
    fi
  }
  __karas_run_startup_command() {
    __karas_in_startup_command=1
    local __karas_command="$${POSIX_SHELL_STARTUP_COMMAND_ENV}" __karas_status
    unset ${POSIX_SHELL_STARTUP_COMMAND_ENV}
    __karas_remove_startup_command_prompt_hook
    unset -f __karas_remove_startup_command_prompt_hook
    builtin history -s "$__karas_command" 2>/dev/null || true
    builtin printf '%s\n' "$__karas_command"
    __karas_in_command=1
    builtin printf "\\033]133;C\\007"
    eval "$__karas_command"
    __karas_status=$?
    builtin printf "\\033]133;D;%s\\007" "$__karas_status"
    unset -f __karas_run_startup_command
    # Why last: functrace runs DEBUG before every statement here, and only the flag keeps it from emitting C.
    unset __karas_in_command __karas_in_startup_command
  }
  __karas_append_prompt_command "__karas_run_startup_command"
fi`
}
