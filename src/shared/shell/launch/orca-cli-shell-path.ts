// Login profiles can rebuild PATH; re-add Karas's CLI first and Karas's own agent copies last.
export const KARAS_CLI_POSIX_PATH_RESTORE = `if [ -n "\${KARAS_CLI_BIN_DIR:-}" ]; then
  case "\${PATH:-}" in
    "$KARAS_CLI_BIN_DIR"|"$KARAS_CLI_BIN_DIR":*) ;;
    *) export PATH="$KARAS_CLI_BIN_DIR\${PATH:+:$PATH}" ;;
  esac
fi
if [ -n "\${KARAS_MANAGED_AGENT_PATH:-}" ]; then
  case ":\${PATH:-}:" in
    *":$KARAS_MANAGED_AGENT_PATH:"*) ;;
    *) export PATH="\${PATH:+$PATH:}$KARAS_MANAGED_AGENT_PATH" ;;
  esac
fi`

// Fish equivalent of KARAS_CLI_POSIX_PATH_RESTORE; never uses bare fish_add_path (which mutates universal $fish_user_paths).
export const KARAS_CLI_FISH_PATH_RESTORE = `if set -q KARAS_CLI_BIN_DIR; and test -n "$KARAS_CLI_BIN_DIR"
  if not set -q PATH[1]; or test "x$PATH[1]" != "x$KARAS_CLI_BIN_DIR"
    set -l _karas_path_rest
    for _karas_path_entry in $PATH
      if test "x$_karas_path_entry" != "x$KARAS_CLI_BIN_DIR"
        set -a _karas_path_rest "$_karas_path_entry"
      end
    end
    set -gx PATH "$KARAS_CLI_BIN_DIR" $_karas_path_rest
  end
end
if set -q KARAS_MANAGED_AGENT_PATH
  for _karas_agent_dir in $KARAS_MANAGED_AGENT_PATH
    if test -n "$_karas_agent_dir"; and not contains -- "$_karas_agent_dir" $PATH
      set -gx PATH $PATH "$_karas_agent_dir"
    end
  end
end`
