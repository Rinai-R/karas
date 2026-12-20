/** Whether any process runs from an karasd slot: its server, or a terminal daemon a candidate spawned there, which outlives the candidate's stop. */
import { quotePosixShell } from '../../../shared/shell/launch/shell-argument-quoting'
import { posixProcessArgsShellFunction } from '../../managed-server/install/orcad-remote-host-support'
import { isOrcadInstallDirLive } from '../../managed-server/install/orcad-remote-gc'
import {
  execCommand,
  isUnconfirmedSshCommandTermination
} from '../../ssh/remote-exec/remote-exec-command'
import { joinRemotePath, type RemoteHostPlatform } from '../../ssh/remote-host/ssh-remote-platform'
import type { OrcadSlotOptions } from '../../managed-server/activation/orcad-recovery-slot'

// Every shell running this probe carries it in argv, so the probe never counts itself.
const PROBE_MARKER = '__KARAS_SLOT_PROCESS_PROBE__'

/** Prints LIVE, DEAD or UNKNOWN; anything unreadable is UNKNOWN. */
export function wslOrcadSlotProcessProbeCommand(
  host: RemoteHostPlatform,
  slotDir: string,
  userDataDir: string
): string {
  const slot = quotePosixShell(`${slotDir.replace(/\/+$/u, '')}/`)
  const daemonDir = quotePosixShell(joinRemotePath(host, userDataDir, 'daemon'))
  const inSlot =
    'grep -F -e "$karasd_slot" -e "$karasd_real/" | ' + `grep -vF -- ${PROBE_MARKER} | grep -q .`
  return [
    `karasd_slot=${slot}; karasd_ddir=${daemonDir}; : ${PROBE_MARKER};`,
    // Node realpaths its entry, so a daemon behind a symlinked home names the resolved slot.
    'karasd_real=$(cd "$karasd_slot" 2>/dev/null && pwd -P) && [ -n "$karasd_real" ] || { echo UNKNOWN; exit 0; };',
    posixProcessArgsShellFunction(),
    // A live daemon whose pid file names it must be identified, not skipped.
    'for karasd_df in "$karasd_ddir"/daemon-v*.pid; do [ -f "$karasd_df" ] || continue;',
    'karasd_dp=$(sed -n \'s/.*"pid":\\([0-9][0-9]*\\).*/\\1/p\' "$karasd_df" | head -n 1);',
    '[ -n "$karasd_dp" ] || continue; kill -0 "$karasd_dp" 2>/dev/null || continue;',
    'karasd_da=$(karasd_args "$karasd_dp") || { echo UNKNOWN; exit 0; };',
    `printf '%s\\n' "$karasd_da" | ${inSlot} && { echo LIVE; exit 0; };`,
    'done;',
    // Capture first so the filters below never list themselves.
    'if karasd_all=$(ps -ww -eo args= 2>/dev/null) && [ -n "$karasd_all" ]; then :;',
    'elif [ -r /proc/self/cmdline ]; then',
    'karasd_all=$(for karasd_p in /proc/[0-9]*; do tr "\\000" " " < "$karasd_p/cmdline" 2>/dev/null; echo; done);',
    'else echo UNKNOWN; exit 0; fi;',
    `if printf '%s\\n' "$karasd_all" | ${inSlot}; then echo LIVE; else echo DEAD; fi`
  ].join(' ')
}

/** True unless both the server's pid file and a process scan prove nothing runs from the slot. */
export async function isWslOrcadSlotInUse(
  slot: OrcadSlotOptions,
  slotDir: string
): Promise<boolean> {
  if (await isOrcadInstallDirLive(slot, slotDir)) {
    return true
  }
  try {
    const answer = await execCommand(
      slot.conn,
      wslOrcadSlotProcessProbeCommand(slot.host, slotDir, slot.userDataDir),
      { wrapCommand: true, signal: slot.signal }
    )
    return answer.trim().split('\n').at(-1)?.trim() !== 'DEAD'
  } catch (error) {
    if (isUnconfirmedSshCommandTermination(error)) {
      throw error
    }
    return true
  }
}
