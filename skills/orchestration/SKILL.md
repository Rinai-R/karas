---
name: orchestration
description: >-
  Run work in separate Karas worker agents and get their results back. Use when
  the user invokes /orchestration, asks for Karas workers or supervision
  (monitor, task DAGs, ask/reply, decision gates), or asks to split,
  parallelize or fan out code changes across agents, worktrees or branches;
  use Karas workers for those. Also use when the work needs a different agent
  (such as Codex from Claude) or its own Karas workspace: "Have Codex (or
  Claude) review this and report back" means a Karas worker of that agent.
  Also use when you are a dispatched worker (a prompt with Task and Dispatch
  IDs: ask, worker_done). Unless the user asks for Karas workers or a named
  agent, searches, reads and research in your workspace stay with your own
  subagents, even in parallel. Use `karas-cli` to hand work off
  with nothing expected back ("hand off", "handover", "give this to another
  agent", "another worktree"), and for terminal control, shell commands,
  worktree management, and reading or waiting on terminals.
---

# Karas Orchestration

This discovery stub loads the version-matched guide from the Karas executable used for this session.

Never substitute a non-Karas subagent tool when the user asked for Karas orchestration.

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
KARAS skills get orchestration
```

That prints the compact, version-matched guide for the exact binary that will handle your
next commands. It covers the normal local coordinator loop and dispatched-worker
obligations. For a conditional action gate such as remote placement, uncertain release
recovery, or expanded DAG work, load only the reference that gate names with
`KARAS skills get orchestration --reference references/<file>.md`
(`--references` lists the names). If that binary rejects `--reference`, run
`KARAS skills get orchestration --full` and read the named bundled reference before acting.

Use the selected executable's `--help` for commands or flags the guide does not cover. A
`runtime_unavailable` error is usually transient while Karas is busy or restarting: wait a few
seconds and retry the command. Before retrying a command that changes something, check whether
it already took effect, and reuse any request ID the error names. `KARAS open` can bring Karas's
window to the front over the user's work, so never run it to retry a failed command. Run it only
when the user asks, or when Karas is really not running: `KARAS status --json` reports
`result.app.running: false` and no `result.app.restarting`, or every command, `KARAS status` included, still cannot connect
after about 30 seconds of retries. If a command fails with `runtime_access_denied`, your
sandbox blocked the connection: re-run it with escalated permissions, and do not run
`KARAS open` or restart Karas. If `skills get` is unknown,
explain that updating Karas restores the guide; use `--help` for read-only discovery and do not
guess unsupported commands.
