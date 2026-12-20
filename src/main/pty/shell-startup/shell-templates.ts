import { FISH_CWD_REPORT_BLOCK } from '../../../shared/shell/fish-cwd-report'
import { KARAS_CLI_FISH_PATH_RESTORE } from '../../../shared/shell/launch/orca-cli-shell-path'
import { SHELL_STARTUP_FEATURE_ENV } from './shell-startup-features'
import { POSIX_SHELL_STARTUP_COMMAND_ENV } from './posix-shell-startup-command'

export const ZSH_WRAPPER_DIR_MARKER_FILE = '.karas-shell-wrapper'

export const ZSH_WRAPPER_DIR_MARKER_CONTENT = `# Karas-generated zsh startup wrapper directory.
# Its presence is how Karas recognises its own wrapper dir instead of treating it
# as the user's ZDOTDIR. Do not edit; the whole directory is regenerated.
`

// Consume feature env before user config so children cannot inherit the selection.
export const ZSH_FEATURE_CHANNEL_BLOCK = `builtin typeset -ga _karas_shell_features
_karas_shell_features=(\${(s:,:)\${${SHELL_STARTUP_FEATURE_ENV}:-}})
builtin unset ${SHELL_STARTUP_FEATURE_ENV}
# Consume now: user config can drop the deferred hook, leaving exported history state to leak into children.
builtin typeset -g _karas_histfile="\${KARAS_HISTFILE:-}"
builtin unset KARAS_HISTFILE
__karas_has_feature() { (( \${_karas_shell_features[(Ie)$1]} )) }`

export const BASH_FEATURE_CHANNEL_BLOCK = `_karas_shell_features=",\${${SHELL_STARTUP_FEATURE_ENV}:-},"
builtin unset ${SHELL_STARTUP_FEATURE_ENV}
__karas_has_feature() { [[ "$_karas_shell_features" == *",$1,"* ]]; }`

export const SHELL_STARTUP_IDENTITY_MARKER_BLOCK = `__karas_has_feature identity && printf "\\033]777;karas-shell-start:%s\\007" "$$"`

// Restore and consume ZDOTDIR before user startup files; reject stale Karas wrapper paths.
export const ZSH_ZDOTDIR_HANDBACK_BLOCK = `__karas_usable_zdotdir() {
  [[ -n "\${1:-}" ]] || return 1
  [[ "$1" != */shell-ready/zsh ]] || return 1
  [[ ! -f "$1/${ZSH_WRAPPER_DIR_MARKER_FILE}" ]] || return 1
  [[ -d "$1" ]]
}
if __karas_usable_zdotdir "\${KARAS_ORIG_ZDOTDIR:-}"; then
  builtin export ZDOTDIR="$KARAS_ORIG_ZDOTDIR"
else
  builtin unset ZDOTDIR
fi
builtin unset KARAS_ORIG_ZDOTDIR KARAS_ZSHENV_SOURCE_DIR
builtin unfunction __karas_usable_zdotdir`

// Parse registration before user code can switch emulation; source at top level to preserve scope.
export const ZSH_USER_ZSHENV_SOURCE_BLOCK = `{
  builtin typeset _karas_user_zshenv="\${ZDOTDIR-$HOME}/.zshenv"
  [[ ! -r "$_karas_user_zshenv" ]] || builtin source -- "$_karas_user_zshenv"
} always {
  builtin unset _karas_user_zshenv
  if (( ! $+_karas_deferred_init_done )); then
    builtin typeset -ag precmd_functions
    (( \${precmd_functions[(Ie)__karas_deferred_init]} )) || precmd_functions+=(__karas_deferred_init)
    __karas_arm_deferred_line_init
  fi
}`

// zle-line-init runs after line editing starts; emit before user hooks can fail and suppress readiness.
export function getZshShellReadyMarkerRegistrationBlock(
  escapedMarker: string,
  supportsStartupCommand = false
): string {
  // Emit the shell-ready marker once on the first prompt so subsequent redraws stay clean.
  const markerBlock = `  if [[ "\${__karas_emit_ready_marker-1}" == 1 ]]; then
    builtin typeset -g __karas_emit_ready_marker=0
    printf "${escapedMarker}"
  fi`
  const startupCommandBlock = supportsStartupCommand
    ? `
  if (( \${+${POSIX_SHELL_STARTUP_COMMAND_ENV}} )); then
    BUFFER="\$${POSIX_SHELL_STARTUP_COMMAND_ENV}"
    CURSOR=\${#BUFFER}
    builtin unset ${POSIX_SHELL_STARTUP_COMMAND_ENV}
    zle accept-line
  fi`
    : ''
  return `# Preserve the original user widget across re-sourcing; builtin/completion widgets cannot chain as plain functions.
if [[ "\${widgets[zle-line-init]:-}" == "user:__karas_prompt_mark" ]]; then
  :
elif (( \${+widgets[zle-line-init]} )) && [[ "\${widgets[zle-line-init]}" == user:* ]]; then
  __karas_prev_line_init_fn="\${widgets[zle-line-init]#user:}"
else
  __karas_prev_line_init_fn=""
fi
__karas_prompt_mark() {
${markerBlock}
  # Call as a function so $WIDGET remains zle-line-init for add-zle-hook-widget dispatchers.
  if [[ -n "\${__karas_prev_line_init_fn:-}" ]]; then
    "\${__karas_prev_line_init_fn}" "$@"
  fi${startupCommandBlock}
}
zle -N zle-line-init __karas_prompt_mark`.replace(/\n\n}\n$/, '\n}\n')
}

// fish_prompt runs after config but before bracketed-paste mode; PostReadyFlushGate covers that gap.
export function getFishShellReadyInitCommand(
  escapedMarker: string,
  emitReadyMarker = true,
  supportsStartupCommand = false
): string {
  const readyMarkerBlock = emitReadyMarker ? `  builtin printf "${escapedMarker}"\n` : ''
  const startupCommandBlock = supportsStartupCommand
    ? `  if set -q ${POSIX_SHELL_STARTUP_COMMAND_ENV}
    set -l __karas_command "\$${POSIX_SHELL_STARTUP_COMMAND_ENV}"
    set -e ${POSIX_SHELL_STARTUP_COMMAND_ENV}
    builtin printf '%s\\n' "$__karas_command"
    eval "$__karas_command"
    return $status
  end\n`
    : ''
  const pathRestoreBlock = KARAS_CLI_FISH_PATH_RESTORE.split('\n')
    .map((line) => (line ? `  ${line}` : line))
    .join('\n')
  return `${FISH_CWD_REPORT_BLOCK}
function __karas_shell_ready_marker --on-event fish_prompt
  functions -e __karas_shell_ready_marker
${pathRestoreBlock}
${readyMarkerBlock}${startupCommandBlock}end`
}
