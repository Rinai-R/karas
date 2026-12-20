/** Plans an update past an incumbent karasd proven not running (#52171): only daemons can hold terminals then. */
import type { OrcadTerminalCensus } from '../../../shared/remote-runtime/orcad-lifecycle/orcad-terminal-census'
import {
  describeDaemonProtocols,
  orcadBuildCanAttachDaemon,
  type OrcadDaemonProtocolFacts
} from './orcad-daemon-protocol-crossing'
import type { OrcadUpdateDecision, OrcadUpdateForce } from './orcad-update-plan'

export function planPastStoppedIncumbent(input: {
  census: OrcadTerminalCensus
  candidateVersion: string
  candidateDaemonProtocol: OrcadDaemonProtocolFacts
  hostDaemonProtocols?: readonly number[]
  force?: OrcadUpdateForce
}): OrcadUpdateDecision {
  const because = input.census.unansweredBecause ?? 'The current karasd is not running.'
  const daemons = input.hostDaemonProtocols
  if (daemons === undefined) {
    return {
      action: 'defer',
      code: 'karasd_update_terminal_census_unavailable',
      reason:
        `${because} Karas could not check whether a terminal daemon is still running, so this ` +
        'update cannot tell whether work is running on the host. Retry.'
    }
  }
  if (daemons.length === 0) {
    return {
      action: 'proceed',
      preservesLiveDaemon: false,
      notes: [
        'The current karasd is not running and no terminal daemon is running, so the update ' +
          'ends nothing.'
      ]
    }
  }
  const unattachable = daemons.filter(
    (protocol) => !orcadBuildCanAttachDaemon(input.candidateDaemonProtocol, protocol)
  )
  if (unattachable.length > 0) {
    return {
      action: 'defer',
      code: 'karasd_update_strands_live_terminals',
      reason:
        `${because} A terminal daemon on this host speaks ${describeDaemonProtocols(unattachable)}, ` +
        `which karasd ${input.candidateVersion} cannot attach to. Updating now would leave any ` +
        'terminals or kept chats it runs unreachable. Update when they have finished.'
    }
  }
  // Either force passes: with karasd stopped nothing runs in-process, and the kept daemon's terminals survive.
  if (!input.force) {
    return {
      action: 'defer',
      code: 'karasd_update_terminal_census_unavailable',
      forceable: true,
      reason:
        `${because} A terminal daemon is still running, and with karasd stopped nothing can ` +
        'count its terminals. Retry, or force the update: the daemon and its terminals are kept.'
    }
  }
  return {
    action: 'proceed',
    // The candidate can attach the daemon, so its uncounted terminals stay alive across the start.
    preservesLiveDaemon: true,
    notes: [
      'Forced while the current karasd is not running and a terminal daemon is. The daemon is ' +
        'kept, and the outgoing version directory stays pinned against GC.'
    ]
  }
}
