import type { CommandSpec } from '../discovery/command-spec'
import { LOCAL_COMMAND_FLAGS } from '../arguments/args'

const SELECTOR_NOTE =
  '--environment names a managed Karas server this machine deployed over SSH (see `karas environment list`); it is a selector here, not a routing flag.'
const DESKTOP_NOTE =
  'Runs on this machine’s Karas desktop app, the same action as Settings > Karas on your SSH hosts. A runtime without the SSH registry (headless `karas serve`) refuses it.'

export const MANAGED_SERVER_COMMAND_SPECS: CommandSpec[] = [
  {
    path: ['environment', 'status'],
    summary: 'Show a managed Karas server’s active version, terminals and pending work',
    usage: 'karas environment status --environment <selector> [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment'],
    notes: [SELECTOR_NOTE, DESKTOP_NOTE],
    examples: ['karas environment status --environment build-box']
  },
  {
    path: ['environment', 'update'],
    summary: 'Update a managed Karas server to this build’s version',
    usage: 'karas environment update --environment <selector> [--force [--yes]] [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment', 'force', 'yes'],
    notes: [
      'Without --force, an update that would restart over running terminals is deferred and reported, not applied.',
      'When the server cannot count its terminals, --force alone still defers. --force --yes goes ahead only if no terminal daemon is running, and terminals the server runs itself end, the same as Update anyway in Settings > Karas on your SSH hosts.',
      SELECTOR_NOTE,
      DESKTOP_NOTE
    ],
    examples: ['karas environment update --environment build-box']
  },
  {
    path: ['environment', 'rollback'],
    destructive: true,
    summary: 'Roll a managed Karas server back to its previous version',
    usage: 'karas environment rollback --environment <selector> [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment'],
    notes: [SELECTOR_NOTE, DESKTOP_NOTE]
  },
  {
    path: ['environment', 'recover'],
    summary: 'Finish or undo a managed Karas server’s interrupted update, rollback or stop',
    usage:
      'karas environment recover --environment <selector> [--accept-changed-state --yes] [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment', 'accept-changed-state', 'yes'],
    notes: [
      'When a rejected build changed profile state, recover refuses rather than restart the previous build over it. --accept-changed-state --yes restores the prelaunch snapshot instead, the same as Restore in Settings > Karas on your SSH hosts; what the rejected build changed is discarded.',
      SELECTOR_NOTE,
      DESKTOP_NOTE
    ],
    examples: [
      'karas environment recover --environment build-box',
      'karas environment recover --environment build-box --accept-changed-state --yes'
    ]
  },
  {
    path: ['environment', 'stop'],
    destructive: true,
    summary: 'Stop a managed Karas server and unlink it from this machine (decommission)',
    usage: 'karas environment stop --environment <selector> --yes [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment', 'yes'],
    notes: [
      'Stops karasd on the SSH host and, once the host proves it exited, removes the server from this machine and disconnects the host. Its terminals end. Connecting the host again sets up a new server. Requires --yes.',
      'If the host cannot prove karasd exited, the server stays linked and the refusal says why; nothing is removed on a guess. For a host that is gone for good, use `karas environment forget`.',
      'If this server is the default host for new projects, choose another one first. `karas environment cancel-stop` withdraws a stop karasd has not acted on yet.',
      SELECTOR_NOTE,
      DESKTOP_NOTE
    ],
    examples: ['karas environment stop --environment build-box --yes']
  },
  {
    path: ['environment', 'forget'],
    destructive: true,
    summary: 'Unlink a managed Karas server (SSH or WSL host) without stopping it',
    usage: 'karas environment forget --environment <selector> --yes [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment', 'yes'],
    notes: [
      'Removes the server from this machine without contacting its host, so the SSH host can then be removed. Use it when the host was deleted or can never be reached again. Requires --yes.',
      'For a WSL host, removes the host from this machine without contacting its distro, for example when Karas can no longer reach its server there.',
      'Nothing on the host is stopped: if it comes back, karasd may still be running there.',
      'The SSH host is left disconnected, since no Karas server serves it any more. Connecting it again (Connect in Karas) sets its server up again, relinking one still running there.',
      SELECTOR_NOTE,
      DESKTOP_NOTE
    ],
    examples: ['karas environment forget --environment build-box --yes']
  },
  {
    path: ['environment', 'cancel-stop'],
    summary: 'Withdraw a managed Karas server stop that karasd has not acted on yet',
    usage: 'karas environment cancel-stop --environment <selector> [--json]',
    allowedFlags: [...LOCAL_COMMAND_FLAGS, 'environment'],
    notes: [SELECTOR_NOTE, DESKTOP_NOTE]
  }
]
