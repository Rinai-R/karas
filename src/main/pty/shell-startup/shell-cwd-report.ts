// Encode only on folder changes; re-send each prompt so a child shell's report cannot stick.
export const BASH_CWD_REPORT_BLOCK = `__karas_osc133_cwd_report() {
  if [[ -n "\${MSYSTEM:-}" && -z "\${WSL_DISTRO_NAME:-}" ]]; then
    # Virtual MSYS mounts need a native path probe; never publish them as Windows root folders.
    case "$PWD" in /[A-Za-z]|/[A-Za-z]/*|//*) ;; *) return 0 ;; esac
  fi
  if [[ "$PWD" != "\${__karas_cwd_reported-}" ]]; then
    __karas_cwd_reported=$PWD
    local LC_ALL=C __karas_e= __karas_c __karas_i
    for (( __karas_i = 0; __karas_i < \${#PWD}; __karas_i++ )); do
      __karas_c=\${PWD:__karas_i:1}
      case $__karas_c in
        [A-Za-z0-9/._~-]) __karas_e+=$__karas_c ;;
        *) builtin printf -v __karas_c '%d' "'$__karas_c"; builtin printf -v __karas_c '%%%02X' $(( __karas_c & 255 )); __karas_e+=$__karas_c ;;
      esac
    done
    if [[ -n "\${MSYSTEM:-}" && -z "\${WSL_DISTRO_NAME:-}" && "$__karas_e" != //* ]]; then
      __karas_e="/\${__karas_e:1:1}:/\${__karas_e:3}"
    fi
    __karas_cwd_encoded=$__karas_e
  fi
  builtin printf '\\033]7;file://localhost%s\\007' "\${__karas_cwd_encoded-}"
}`

export const ZSH_CWD_REPORT_BLOCK = `__karas_cwd_report() {
  builtin emulate -L zsh
  builtin setopt no_multibyte
  if [[ $PWD != \${__karas_cwd_reported-} ]]; then
    builtin typeset -g __karas_cwd_reported=$PWD
    local __karas_e= __karas_c __karas_i
    for (( __karas_i = 1; __karas_i <= $#PWD; __karas_i++ )); do
      __karas_c=$PWD[__karas_i]
      case $__karas_c in
        ([A-Za-z0-9/._~-]) __karas_e+=$__karas_c ;;
        (*) builtin printf -v __karas_c '%d' "'$__karas_c"; builtin printf -v __karas_c '%%%02X' $(( __karas_c & 255 )); __karas_e+=$__karas_c ;;
      esac
    done
    builtin typeset -g __karas_cwd_encoded=$__karas_e
  fi
  builtin printf '\\033]7;file://localhost%s\\007' "\${__karas_cwd_encoded-}"
}`
