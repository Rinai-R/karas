# Low-level topology

```text
KARAS terminal create --worktree active --title <task_name> --command "<agent_command>" --json
KARAS terminal wait --terminal <handle> --for tui-idle --timeout-ms 60000 --json
KARAS orchestration dispatch --task <task_id> --to <handle> --inject
```

To give a Task to a terminal or chat Karas did not start:

```text
KARAS orchestration worker-start --task <task_id> --terminal <handle> --json
```
