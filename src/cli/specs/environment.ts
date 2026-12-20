import type { CommandSpec } from '../discovery/command-spec'
import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'
import { LOCAL_COMMAND_FLAGS } from '../arguments/args'

export const ENVIRONMENT_COMMAND_SPECS: CommandSpec[] = [
  {
    path: ['host', 'name'],
    summary: 'Show or set the name this Karas runtime reports to connected clients',
    usage: 'karas host name [--name <name>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'name'],
    notes: [
      'With --name, updates the answering runtime over its authenticated connection. Use an empty value to return to the detected computer name.',
      'Without --name, prints the name and platform the answering runtime reports.'
    ],
    examples: ['karas host name', 'karas host name --name build-server']
  },
  {
    path: ['host', 'list'],
    summary: 'List every machine this Karas host can target, and how to name each one',
    usage: 'karas host list [--include-wsl] [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'include-wsl'],
    booleanFlags: ['include-wsl'],
    notes: [
      'Answers "what can I target and what do I pass" in one place: this machine, the SSH targets registered on it, and the Karas servers paired with it.',
      'The three kinds are reached differently. A paired Karas server is a connection, selected with --environment <name>. An SSH target is a machine the connected Karas host reaches, selected with --host ssh:<id>. Passing one where the other belongs is the most common way to get an empty or missing-host answer.',
      'Commands that take --host also accept any name this list prints, such as --host "this machine" or --host <ssh-target-name> (except `karas host rm`, which takes only the ssh:<target-id> form). A name two hosts share is refused with the exact flag for each.',
      'SSH rows include the detected remote platform after that target has connected (linux, darwin, or win32); disconnected or older targets report platform unknown.',
      'SSH rows also include whether the target is currently connected and its lifecycle status when known.',
      'Use --include-wsl to contact paired desktops for their WSL hosts and selectors. This leaves stopped distros asleep.',
      'Paired-server rows come from the pairing store and report platform unknown; ask one server directly with `karas host name --environment <name>`.',
      "SSH targets are read from this machine's own Karas runtime, so this lists that machine's targets and not another server's. Run `karas host list` on the other machine to see the targets registered there.",
      '--environment and --pairing-code are rejected rather than ignored: paired servers come from this machine\u2019s pairing store, so a routed answer would describe two machines at once.',
      'To see which of these hosts a project is set up on, run `karas project setups --environment local` for this machine and `karas project setups --environment <id>` for each paired server.'
    ],
    examples: ['karas host list', 'karas host list --json', 'karas host list --include-wsl']
  },
  {
    path: ['host', 'rm'],
    destructive: true,
    summary: 'Remove one saved SSH target from this Karas host',
    usage: 'karas host rm --host ssh:<target-id> [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'host'],
    notes: [
      'Removes the target the same way Settings does: its connection closes, and the passive ~/.ssh/config import does not add the alias back. Restore removed hosts in Settings brings it back.',
      'Takes only the --host ssh:<target-id> form that `karas host list` prints. This machine and paired Karas servers are refused; remove a paired server with `karas environment rm`.',
      '--environment and --pairing-code are rejected rather than ignored: SSH targets are removed from this machine\u2019s own Karas runtime.'
    ],
    examples: [
      'karas host rm --host ssh:ssh-1783599077486-fyasux',
      'karas host rm --host ssh:ssh-1783599077486-fyasux --json'
    ]
  },
  {
    path: ['environment', 'add'],
    summary: 'Save a remote Karas runtime environment from a pairing code',
    usage: 'karas environment add --name <name> --pairing-code <code> [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'pairing-code', 'name'],
    examples: ['karas environment add --name work-laptop --pairing-code karas://pair?code=...']
  },
  {
    path: ['environment', 'list'],
    summary: 'List saved Karas runtime environments',
    usage: 'karas environment list [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS],
    notes: [
      'Answers from this machine\u2019s pairing store. --environment and --pairing-code are rejected rather than ignored, because there is no other host that could answer.'
    ]
  },
  {
    path: ['environment', 'show'],
    summary: 'Show one saved Karas runtime environment',
    usage: 'karas environment show --environment <selector> [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment']
  },
  {
    path: ['environment', 'rm'],
    destructive: true,
    summary: 'Remove one saved Karas runtime environment',
    usage: 'karas environment rm --environment <selector> [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment']
  }
]
