import type { CommandSpec } from '../discovery/command-spec'
import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'

// Separate from `karas account` (agent accounts): this is the host's own Karas account.
export const AUTH_COMMAND_SPECS: CommandSpec[] = [
  {
    path: ['auth', 'login'],
    summary: "Sign this host's Karas in to your Karas account",
    usage: 'karas auth login [--org <id|name>] [--switch] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'org', 'switch'],
    notes: [
      'Prints a link to open in any browser, and a code. Sign in there, check the page shows the same code, and approve; nothing is pasted back.',
      'The running Karas on this host keeps the sign-in; this command never writes it. Start Karas on this host first.',
      '--switch replaces an account that is already signed in. --org picks the organization when you belong to more than one.'
    ],
    examples: ['karas auth login', 'karas auth login --org Acme', 'karas auth login --switch']
  },
  {
    path: ['auth', 'status'],
    summary: "Show which Karas account this host's Karas is signed in to",
    usage: 'karas auth status [--json]',
    allowedFlags: [...GLOBAL_FLAGS],
    notes: ['Exits 0 when signed in and 1 otherwise.'],
    examples: ['karas auth status']
  },
  {
    path: ['auth', 'logout'],
    summary: "Sign this host's Karas out of its Karas account",
    usage: 'karas auth logout [--json]',
    allowedFlags: [...GLOBAL_FLAGS],
    examples: ['karas auth logout']
  }
]
