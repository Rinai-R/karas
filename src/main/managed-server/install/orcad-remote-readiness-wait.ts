// Wait on-host in one bounded exec; repeated SSH polling spawned process bursts and triggered Windows EDR.
import { quotePosixShell } from '../../../shared/shell/launch/shell-argument-quoting'
import {
  isWindowsRemoteHost,
  joinRemotePath,
  type RemoteHostPlatform
} from '../../ssh/remote-host/ssh-remote-platform'
import {
  KARASD_PID_FILENAME,
  KARASD_PID_MACHINE_FILENAME,
  KARASD_READINESS_FILENAME,
  KARASD_READINESS_MAX_BYTES,
  KARASD_LAUNCH_MACHINE_COMMAND,
  POSIX_NO_SUCH_PROCESS_CASE
} from './orcad-remote-host-support'
import {
  parseOrcadReadinessOutput,
  readOrcadReadinessCommand,
  type OrcadReadinessParse
} from './orcad-remote-launch'
import {
  orcadWindowsSlotOpCommand,
  readOrcadWindowsEncodedAnswer
} from './orcad-remote-windows-node'
import { KARASD_WINDOWS_READINESS_MARKER } from '../host-state/orcad-windows-host-script'

// Stay below the 30-second exec timeout so waits can answer before channel expiry.
export const KARASD_READINESS_WAIT_MAX_SECONDS = 20

const KARASD_LAUNCH_EXITED_MARKER = 'KARASD_LAUNCH_EXITED'

function posixReadinessWaitCommand(
  host: RemoteHostPlatform,
  remoteInstallDir: string,
  waitSeconds: number
): string {
  const file = quotePosixShell(joinRemotePath(host, remoteInstallDir, KARASD_READINESS_FILENAME))
  const read = `head -c ${KARASD_READINESS_MAX_BYTES + 1} ${file} 2>/dev/null`
  const pidFile = quotePosixShell(joinRemotePath(host, remoteInstallDir, KARASD_PID_FILENAME))
  const pidMachine = quotePosixShell(
    joinRemotePath(host, remoteInstallDir, KARASD_PID_MACHINE_FILENAME)
  )
  return [
    // Fail early only on proven exit from the launching machine; shared homes and unverified PIDs must keep waiting.
    `karasd_launch_here() { karasd_recorded=$(cat ${pidMachine} 2>/dev/null) && [ -n "$karasd_recorded" ] && [ "$karasd_recorded" = "$(${KARASD_LAUNCH_MACHINE_COMMAND} 2>/dev/null)" ]; };`,
    `karasd_launch_exited() { karasd_launch_here || return 1; pid=$(cat ${pidFile} 2>/dev/null); case "$pid" in "" | *[!0-9]*) return 1;; esac;`,
    `probe_error=$(LC_ALL=C kill -0 "$pid" 2>&1) || { case "$probe_error" in ${POSIX_NO_SUCH_PROCESS_CASE}) return 0;; esac; return 1; };`,
    // A zombie has exited too. /proc first (minimal distros ship no ps, #65477); ps on macOS. State follows the last ") ".
    'if karasd_launch_stat=$(cat "/proc/$pid/stat" 2>/dev/null); then karasd_launch_stat=${karasd_launch_stat##*") "};',
    'else karasd_launch_stat=$(ps -o stat= -p "$pid" 2>/dev/null) || karasd_launch_stat=; fi;',
    'case "$karasd_launch_stat" in Z*) return 0;; esac; return 1; };',
    // Probe fractional sleep once; POSIX hosts may support only integer seconds.
    'if sleep 0.05 2>/dev/null; then karasd_readiness_wait_step=0.05; karasd_readiness_full_every=5;',
    'else karasd_readiness_wait_step=1; karasd_readiness_full_every=1; fi;',
    // Bound elapsed time, not iterations: slow filesystem reads otherwise overrun the client exec deadline.
    `karasd_readiness_wait_end=$(($(date +%s) + ${waitSeconds})); karasd_readiness_polls=0;`,
    // Between full checks (every 0.25 s) only a builtin test watches for the file, so polling spawns nothing.
    `while :; do if [ -s ${file} ] || [ $((karasd_readiness_polls % karasd_readiness_full_every)) -eq 0 ]; then`,
    '[ "$(date +%s)" -lt "$karasd_readiness_wait_end" ] || break;',
    `[ "$(${read} | wc -l)" -gt 0 ] && break;`,
    `[ "$(${read} | wc -c)" -gt ${KARASD_READINESS_MAX_BYTES} ] && break;`,
    `karasd_launch_exited && { echo ${KARASD_LAUNCH_EXITED_MARKER}; break; };`,
    'fi; karasd_readiness_polls=$((karasd_readiness_polls + 1)); sleep "$karasd_readiness_wait_step"; done;',
    `${read} || true`
  ].join(' ')
}

export function orcadReadinessWaitCommand(
  host: RemoteHostPlatform,
  remoteInstallDir: string,
  waitSeconds: number
): string {
  const seconds = Math.max(0, Math.min(KARASD_READINESS_WAIT_MAX_SECONDS, Math.ceil(waitSeconds)))
  if (!isWindowsRemoteHost(host)) {
    return posixReadinessWaitCommand(host, remoteInstallDir, seconds)
  }
  return orcadWindowsSlotOpCommand(host, remoteInstallDir, 'readiness-wait', [
    joinRemotePath(host, remoteInstallDir, KARASD_READINESS_FILENAME),
    String(KARASD_READINESS_MAX_BYTES),
    String(seconds)
  ])
}

export function parseOrcadReadinessWaitOutput(
  host: RemoteHostPlatform,
  output: string
): OrcadReadinessParse {
  return parseOrcadReadinessOutput(
    isWindowsRemoteHost(host)
      ? (readOrcadWindowsEncodedAnswer(output, KARASD_WINDOWS_READINESS_MARKER) ?? '')
      : withoutLaunchExitedMarker(output)
  )
}

export function orcadLaunchExitedDuringWait(host: RemoteHostPlatform, output: string): boolean {
  return !isWindowsRemoteHost(host) && output.startsWith(`${KARASD_LAUNCH_EXITED_MARKER}\n`)
}

function withoutLaunchExitedMarker(output: string): string {
  return output.startsWith(`${KARASD_LAUNCH_EXITED_MARKER}\n`)
    ? output.slice(KARASD_LAUNCH_EXITED_MARKER.length + 1)
    : output
}

export function readOrcadReadinessNowCommand(
  host: RemoteHostPlatform,
  remoteInstallDir: string
): string {
  // Windows host wait with zero delay substitutes for the unavailable head command.
  return isWindowsRemoteHost(host)
    ? orcadReadinessWaitCommand(host, remoteInstallDir, 0)
    : readOrcadReadinessCommand(host, remoteInstallDir)
}
