/** macOS pins Local Network attribution at spawn: SSH-launched terminals can lose LAN access after sshd-session exits (#25934; Apple TN3179). Record the nearest session plus start time and matching slot PID; preserve earlier attribution while a live terminal daemon survives karasd restarts. */
import { quotePosixShell } from '../../../shared/shell/launch/shell-argument-quoting'
import { joinRemotePath, type RemoteHostPlatform } from '../../ssh/remote-host/ssh-remote-platform'
import { KARASD_PID_FILENAME } from './orcad-remote-host-support'

export const KARASD_LAUNCH_SSH_SESSION_FILENAME = '.karasd-launch-ssh-session'

const LOCAL_NETWORK_PRIVACY_MAJOR = 15
// Bounds the ancestor walk; real chains are a few processes deep.
const MAX_ANCESTOR_DEPTH = 32

export function recordsOrcadLaunchSshSession(host: RemoteHostPlatform): boolean {
  return host.os === 'darwin'
}

/** Choose the nearest sshd ancestor, which exits with this session; a listener farther up would remain alive. */
export function orcadSshSessionAncestorShellFunction(): string {
  return (
    'karasd_ssh_session() { karasd_sp=$1; karasd_si=0; ' +
    `while [ "$karasd_si" -lt ${MAX_ANCESTOR_DEPTH} ]; do ` +
    'case "$karasd_sp" in "" | *[!0-9]* | 0 | 1) return 1;; esac; ' +
    'karasd_sc=$(ps -o comm= -p "$karasd_sp" 2>/dev/null) || return 1; ' +
    'case "${karasd_sc##*/}" in sshd*) ' +
    'karasd_ss=$(ps -o lstart= -p "$karasd_sp" 2>/dev/null) || return 1; ' +
    // Why unquoted: normalizes lstart's padding so a later read compares equal.
    'echo "$karasd_sp" $karasd_ss; return 0;; esac; ' +
    'karasd_sp=$(ps -o ppid= -p "$karasd_sp" 2>/dev/null | tr -d " "); ' +
    'karasd_si=$((karasd_si + 1)); done; return 1; };'
  )
}

/** Capture before detach without failing launch. */
export function captureOrcadLaunchSshSessionCommand(): string {
  return (
    `${orcadSshSessionAncestorShellFunction()} ` +
    'karasd_session=$(karasd_ssh_session "$$" 2>/dev/null) || karasd_session=;'
  )
}

function recordPath(host: RemoteHostPlatform, userDataDir: string): string {
  return quotePosixShell(joinRemotePath(host, userDataDir, KARASD_LAUNCH_SSH_SESSION_FILENAME))
}

/** Return 0 for this root's live daemon, 1 for absence, 2 for unreadable argv; PID files alone may name recycled processes. */
function liveDaemonShellFunction(host: RemoteHostPlatform, userDataDir: string): string {
  const daemonDir = quotePosixShell(joinRemotePath(host, userDataDir, 'daemon'))
  return (
    `karasd_daemon_live() { karasd_ddir=${daemonDir}; for karasd_df in "$karasd_ddir"/daemon-v*.pid; do ` +
    '[ -f "$karasd_df" ] || continue; ' +
    'karasd_dp=$(sed -n \'s/.*"pid":\\([0-9][0-9]*\\).*/\\1/p\' "$karasd_df" | head -n 1); ' +
    '[ -n "$karasd_dp" ] || continue; ' +
    'kill -0 "$karasd_dp" 2>/dev/null || continue; ' +
    'karasd_da=$(ps -o args= -p "$karasd_dp" 2>/dev/null); [ -n "$karasd_da" ] || return 2; ' +
    'case "$karasd_da" in *daemon-entry*"$karasd_ddir"* | *"$karasd_ddir"*daemon-entry*) return 0;; esac; ' +
    'done; return 1; };'
  )
}

/** After recording $!, preserve the live daemon's earlier session; otherwise record this launch's session. */
export function writeOrcadLaunchSshSessionCommand(
  host: RemoteHostPlatform,
  userDataDir: string
): string {
  const file = recordPath(host, userDataDir)
  return (
    // First-deploy detach may run before karasd creates its data root.
    `{ karasd_bg=$!; ( umask 077; mkdir -p ${quotePosixShell(userDataDir)} ); ` +
    `${liveDaemonShellFunction(host, userDataDir)} ` +
    'karasd_daemon_live; karasd_dl=$?; ' +
    'if [ "$karasd_dl" = 0 ]; then ' +
    `karasd_prev=$(cat ${file}); rm -f ${file}; set -- $karasd_prev; ` +
    `[ "$#" -lt 3 ] || { shift; ( umask 077; echo "$karasd_bg" "$@" > ${file} ); }; ` +
    // Unreadable daemon identity leaves attribution unknown, never assigned to this launch.
    `elif [ "$karasd_dl" = 2 ]; then rm -f ${file}; ` +
    `else rm -f ${file}; [ -z "$karasd_session" ] || ` +
    `( umask 077; echo "$karasd_bg" $karasd_session > ${file} ); fi; :; } 2>/dev/null`
  )
}

export function orcadLaunchSshSessionProbeCommand(
  host: RemoteHostPlatform,
  remoteInstallDir: string,
  userDataDir: string
): string {
  const file = recordPath(host, userDataDir)
  const pidFile = quotePosixShell(joinRemotePath(host, remoteInstallDir, KARASD_PID_FILENAME))
  return [
    'karasd_mac=$(sw_vers -productVersion 2>/dev/null) || { echo NOT_APPLICABLE; exit 0; };',
    'karasd_major=${karasd_mac%%.*};',
    'case "$karasd_major" in "" | *[!0-9]*) echo UNVERIFIABLE; exit 0;; esac;',
    `[ "$karasd_major" -ge ${LOCAL_NETWORK_PRIVACY_MAJOR} ] || { echo NOT_APPLICABLE; exit 0; };`,
    `karasd_rec=$(cat ${file} 2>/dev/null) || { echo NOT_RECORDED; exit 0; };`,
    `karasd_pid=$(cat ${pidFile} 2>/dev/null);`,
    'set -- $karasd_rec;',
    'case "$1:$2" in *[!0-9:]* | :* | *:) echo NOT_RECORDED; exit 0;; esac;',
    '[ "$1" = "$karasd_pid" ] || { echo NOT_RECORDED; exit 0; };',
    'karasd_sshd=$2; shift 2; karasd_want=$*;',
    // A ps that can't list this shell can't prove another process absent.
    'ps -o pid= -p "$$" >/dev/null 2>&1 || { echo UNVERIFIABLE; exit 0; };',
    'karasd_now=$(ps -o lstart= -p "$karasd_sshd" 2>/dev/null); karasd_now=$(echo $karasd_now);',
    // A reused PID with another start time is a different process: the session is gone.
    'if [ -z "$karasd_now" ] || [ "$karasd_now" != "$karasd_want" ]; then echo EXITED; else echo LIVE; fi'
  ].join(' ')
}

/** `not-recorded` covers older launches and clients: the condition is unknown, never assumed. */
export type OrcadLaunchSshSession =
  | 'live'
  | 'exited'
  | 'unverifiable'
  | 'not-recorded'
  | 'not-applicable'

export function parseOrcadLaunchSshSession(output: string): OrcadLaunchSshSession {
  switch (output.trim().split('\n').pop()?.trim() ?? '') {
    case 'LIVE':
      return 'live'
    case 'EXITED':
      return 'exited'
    case 'NOT_RECORDED':
      return 'not-recorded'
    case 'NOT_APPLICABLE':
      return 'not-applicable'
    default:
      return 'unverifiable'
  }
}
