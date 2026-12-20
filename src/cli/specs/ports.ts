import type { CommandSpec } from '../discovery/command-spec'
import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'

export const PORTS_COMMAND_SPECS: CommandSpec[] = [
  {
    path: ['ports'],
    summary: 'List the listening ports Karas detected for a workspace',
    usage: 'karas ports [--worktree <selector>] [--all] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'worktree', 'all'],
    notes: [
      'Defaults to the Karas workspace that contains the current directory.',
      'Scans the host the workspace runs on and lists the ports Karas tied to it, by process working directory (match=cwd) or command line (match=command).',
      '--all lists every listener found on that host, including other workspaces and processes Karas could not tie to one. A native folder workspace needs --all, because Karas does not tie ports to folders.',
      'url is the address the dev server printed in a Karas terminal; it is missing when Karas did not see one.'
    ],
    examples: [
      'karas ports',
      'karas ports --worktree branch:feature/login --json',
      'karas ports --all',
      "karas ports --json | jq -r '.result.ports[0].advertisedUrl'"
    ]
  }
]
