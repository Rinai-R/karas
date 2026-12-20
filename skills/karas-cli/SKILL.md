---
name: karas-cli
description: >-
  Operate Karas-managed worktrees, folder contexts, terminals, repos, automations, worktree
  comments, and Karas's embedded browser through the `karas` CLI. Use when the user says
  "$karas-cli", "Karas worktree", "child worktree", "spawn codex/claude in a worktree",
  "read/wait/send Karas terminal", "handoff" / "handover" / "give this to another agent",
  "ask/tell/message another agent" (including an agent on a paired Karas server), or
  "Karas browser". Also use for opening, testing, screenshotting, or checking how a local or
  external web page renders while working in Karas, unless the user or project names another
  browser tool; plain HTTP or API calls (curl, fetch) do not need it. Prefer it over raw git
  worktree, ad hoc PTYs, or Computer Use when Karas state is involved. Use Computer Use only
  when a visible window needs GUI control that a CLI, filesystem, or API cannot do.
---

# Karas CLI

This discovery stub loads the version-matched guide from the Karas executable used for this session.

## Resolve the CLI for this session

Choose the executable once and reuse it for every later command:

- If the `KARAS_CLI_COMMAND` environment variable is set, use its value. Karas exports it
  in sessions it starts when it knows their executable, such as WSL terminals and agent
  chats.
- Otherwise, in a dev checkout whose session exposes `KARAS_DEV_REPO_ROOT`, use `karas-dev`.
- Otherwise, on Linux outside a Karas-managed terminal, use the packaged `karas-ide` launcher.
- Otherwise, use `karas`.

Below, `KARAS` is a placeholder for the executable you resolved. Substitute it before
running anything; do not create a shell variable or run `KARAS` literally. This works the
same way in POSIX shells, PowerShell, and cmd.exe.

If the selected executable cannot run, report its exact error and stop. Do not fall through
to another executable, which could silently target a different Karas build. Exception: on
Windows, when `KARAS_CLI_COMMAND` or `KARAS_TERMINAL_HANDLE` is set (Karas supplied the
executable), a sandboxed shell that reports it as not recognized or access denied before
Karas itself runs cannot read Karas's install. Re-run that command, and later Karas commands,
with escalated permissions before giving up.

## Load the version-matched guide before running Karas commands

```text
KARAS skills get karas-cli
```

Run `skills get` as shown, without `--json`: `--json` packs the guide into one escaped line.
If your tool cuts the middle out of the guide, read only the missing line range rather than
loading the whole guide again. Prefer `--json` for other commands. Use the selected
executable's `--help` for commands or flags the guide does not cover. A
`runtime_unavailable` error is usually transient while Karas is busy or restarting: wait a
few seconds and retry the command. Before retrying a command that changes something, check
whether it already took effect, and reuse any request ID the error names. `KARAS open` can
bring Karas's window to the front over the user's work, so never run it to retry a failed
command. Run it only when the user asks, or when Karas is really not running:
`KARAS status --json` reports `result.app.running: false` and no `result.app.restarting`, or every command, `KARAS status`
included, still cannot connect after about 30 seconds of retries. If a command fails with
`runtime_access_denied`, your sandbox blocked the connection: re-run it with escalated
permissions, and do not run `KARAS open` or restart Karas. If `skills get` is unknown, explain
that updating Karas restores the guide; use `--help` for read-only discovery and do not guess
unsupported commands.
