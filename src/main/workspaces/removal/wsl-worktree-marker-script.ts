import { quotePosixShell } from '../../../shared/shell/launch/shell-argument-quoting'
import type { RemoveLocalWorktreeMarkerOptions } from './local-worktree-filesystem'

const PARSE_KARAS_GITDIR_LINE = [
  'karas_line=$(LC_ALL=C head -n 1 ./.git)',
  'karas_line="${karas_line%"${karas_line##*[![:space:]]}"}"',
  'case "$karas_line" in [Gg][Ii][Tt][Dd][Ii][Rr]:*) karas_gitdir=${karas_line#*:}; karas_gitdir="${karas_gitdir#"${karas_gitdir%%[![:space:]]*}"}" ;; *) karas_gitdir="" ;; esac'
].join(' && ')

const VERIFY_MARKER_BATCH_AND_RM = quotePosixShell(
  [
    'karas_t=$1; karas_rm=$2; karas_mid=$3; karas_sgd=$4; shift 4;',
    '[ "$(LC_ALL=C stat -c \'%F#%d:%i\' -- "$karas_t" 2>/dev/null)" = "$karas_rm" ] || exit 4;',
    '[ "$(LC_ALL=C stat -c \'%F#%d:%i\' -- . 2>/dev/null)" = "$karas_rm" ] || exit 4;',
    "if karas_m=$(LC_ALL=C stat -c '%F#%d:%i' -- ./.git 2>&1); then",
    "case \"$karas_m\" in 'regular file#'*|'regular empty file#'*) ;; *) exit 4 ;; esac;",
    '[ "${karas_m#*#}" = "$karas_mid" ] || exit 4;',
    'karas_line=$(LC_ALL=C head -n 1 ./.git) || exit 4;',
    'karas_line="${karas_line%"${karas_line##*[![:space:]]}"}";',
    'case "$karas_line" in [Gg][Ii][Tt][Dd][Ii][Rr]:*) karas_gd=${karas_line#*:}; karas_gd="${karas_gd#"${karas_gd%%[![:space:]]*}"}" ;; *) karas_gd="" ;; esac;',
    '[ "$karas_gd" = "$karas_sgd" ] || exit 4;',
    'LC_ALL=C exec rm -rf -- "$@";',
    "else case \"$karas_m\" in *': No such file or directory'|*': Not a directory') exit 0 ;; *) printf '%s\\n' \"$karas_m\" >&2; exit 1 ;; esac; fi"
  ].join(' ')
)

const VERIFY_MARKERLESS_BATCH_AND_RM = quotePosixShell(
  [
    'karas_t=$1; karas_rm=$2; shift 2;',
    '[ "$(LC_ALL=C stat -c \'%F#%d:%i\' -- "$karas_t" 2>/dev/null)" = "$karas_rm" ] || exit 4;',
    '[ "$(LC_ALL=C stat -c \'%F#%d:%i\' -- . 2>/dev/null)" = "$karas_rm" ] || exit 4;',
    "if LC_ALL=C stat -c '%F' -- ./.git >/dev/null 2>&1; then exit 4; fi;",
    'LC_ALL=C exec rm -rf -- "$@"'
  ].join(' ')
)

// Pin the sweep to a subshell cwd verified against karas_root_meta, re-verify before each rm batch, and exit the subshell before rmdir (#16463).
export function buildWslMarkerLastScript(
  target: string,
  {
    expectedMarker,
    forbidAnyMarker = false,
    expectedRoot,
    requireMarker = false
  }: RemoveLocalWorktreeMarkerOptions
): string {
  const expectedClause = forbidAnyMarker
    ? ' || true'
    : expectedMarker !== undefined
      ? ` || [ "$karas_gitdir#$karas_marker_ino" != ${quotePosixShell(expectedMarker)} ]`
      : ''
  const expectedRootClause =
    expectedRoot !== undefined
      ? `if [ "\${karas_root_meta#*#}" != ${quotePosixShell(expectedRoot)} ]; then exit 4; fi;`
      : ''
  const markerlessBranch = requireMarker
    ? "if LC_ALL=C stat -c '%F' -- ./.git >/dev/null 2>&1; then exit 4; fi;"
    : [
        "if LC_ALL=C stat -c '%F' -- ./.git >/dev/null 2>&1; then exit 4; fi &&",
        `karas_find_status=0; LC_ALL=C find -P . -mindepth 1 -maxdepth 1 ! -name .git -exec sh -c ${VERIFY_MARKERLESS_BATCH_AND_RM} sh "$karas_target" "$karas_root_meta" {} + || karas_find_status=$?;`,
        'karas_cur_root=$(LC_ALL=C stat -c \'%F#%d:%i\' -- "$karas_target") || exit $? &&',
        'case "$karas_cur_root" in \'directory#\'*) ;; *) echo "Refusing to delete non-directory worktree path" >&2; exit 3 ;; esac &&',
        'if [ "$karas_cur_root" != "$karas_root_meta" ]; then exit 4; fi &&',
        "if karas_after=$(LC_ALL=C stat -c '%F' -- ./.git 2>&1); then exit 4;",
        'else case "$karas_after" in *\': No such file or directory\'|*\': Not a directory\') if [ "$karas_find_status" -ne 0 ]; then exit "$karas_find_status"; fi ;; *) printf \'%s\\n\' "$karas_after" >&2; exit 1 ;; esac; fi;'
      ].join(' ')
  return [
    `karas_target=${target};`,
    'karas_root_meta=$(LC_ALL=C stat -c \'%F#%d:%i\' -- "$karas_target") || exit $?;',
    'case "$karas_root_meta" in \'directory#\'*) ;; *) echo "Refusing to delete non-directory worktree path" >&2; exit 3 ;; esac;',
    expectedRootClause,
    '( cd -P -- "$karas_target" || exit $?;',
    "karas_pwd_meta=$(LC_ALL=C stat -c '%F#%d:%i' -- .) || exit $?;",
    'if [ "$karas_pwd_meta" != "$karas_root_meta" ]; then exit 4; fi;',
    "if karas_meta=$(LC_ALL=C stat -c '%F#%d:%i#%i' -- ./.git 2>&1); then karas_has_git=1;",
    "else case \"$karas_meta\" in *': No such file or directory'|*': Not a directory') karas_has_git=0 ;; *) printf '%s\\n' \"$karas_meta\" >&2; exit 1 ;; esac; fi;",
    'if [ "$karas_has_git" = 1 ]; then',
    "case \"$karas_meta\" in 'regular file#'*|'regular empty file#'*) ;; *) exit 4 ;; esac &&",
    'karas_rest=${karas_meta#*#} && karas_marker_id=${karas_rest%#*} && karas_marker_ino=${karas_rest#*#} &&',
    `${PARSE_KARAS_GITDIR_LINE} &&`,
    `if [ -z "$karas_gitdir" ]${expectedClause}; then exit 4; fi &&`,
    'karas_saved_gitdir=$karas_gitdir &&',
    `karas_find_status=0; if [ -n "$(LC_ALL=C find -P . -mindepth 1 -maxdepth 1 -name .git -print)" ]; then LC_ALL=C find -P . -mindepth 1 -maxdepth 1 ! -name .git -exec sh -c ${VERIFY_MARKER_BATCH_AND_RM} sh "$karas_target" "$karas_root_meta" "$karas_marker_id" "$karas_saved_gitdir" {} + || karas_find_status=$?; else LC_ALL=C find -P . -mindepth 1 -maxdepth 1 \\( ! -iname .git -o ! -samefile ./.git \\) -exec sh -c ${VERIFY_MARKER_BATCH_AND_RM} sh "$karas_target" "$karas_root_meta" "$karas_marker_id" "$karas_saved_gitdir" {} + || karas_find_status=$?; fi;`,
    'karas_cur_root=$(LC_ALL=C stat -c \'%F#%d:%i\' -- "$karas_target") || exit $? &&',
    'case "$karas_cur_root" in \'directory#\'*) ;; *) echo "Refusing to delete non-directory worktree path" >&2; exit 3 ;; esac &&',
    'if [ "$karas_cur_root" != "$karas_root_meta" ]; then exit 4; fi &&',
    "if karas_after=$(LC_ALL=C stat -c '%F#%d:%i' -- ./.git 2>&1); then",
    "case \"$karas_after\" in 'regular file#'*|'regular empty file#'*) ;; *) exit 4 ;; esac &&",
    'if [ "${karas_after#*#}" != "$karas_marker_id" ]; then exit 4; fi &&',
    `${PARSE_KARAS_GITDIR_LINE} &&`,
    'if [ "$karas_gitdir" != "$karas_saved_gitdir" ]; then exit 4; fi &&',
    'if [ "$karas_find_status" -ne 0 ]; then exit "$karas_find_status"; fi &&',
    'LC_ALL=C rm -f -- ./.git;',
    'else case "$karas_after" in *\': No such file or directory\'|*\': Not a directory\') if [ "$karas_find_status" -ne 0 ]; then exit "$karas_find_status"; fi ;; *) printf \'%s\\n\' "$karas_after" >&2; exit 1 ;; esac; fi;',
    'else',
    markerlessBranch,
    'fi ) || exit $?;',
    'karas_cur_root=$(LC_ALL=C stat -c \'%F#%d:%i\' -- "$karas_target") || exit $?;',
    'case "$karas_cur_root" in \'directory#\'*) ;; *) echo "Refusing to delete non-directory worktree path" >&2; exit 3 ;; esac;',
    'if [ "$karas_cur_root" != "$karas_root_meta" ]; then exit 4; fi;',
    'if ! LC_ALL=C rmdir -- "$karas_target"; then',
    'if LC_ALL=C stat -c \'%F\' -- "$karas_target/.git" >/dev/null 2>&1; then exit 4; fi;',
    'karas_after_root=$(LC_ALL=C stat -c \'%F#%d:%i\' -- "$karas_target" 2>/dev/null || true);',
    'if [ -n "$karas_after_root" ] && [ "$karas_after_root" != "$karas_root_meta" ]; then exit 4; fi;',
    'if [ -n "$(LC_ALL=C ls -A -- "$karas_target" 2>/dev/null)" ]; then exit 5; fi;',
    'exit 1;',
    'fi'
  ]
    .filter(Boolean)
    .join(' ')
}
