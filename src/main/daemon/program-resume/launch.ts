import { constants } from 'node:fs'
import { access, stat } from 'node:fs/promises'
import { delimiter, isAbsolute, join } from 'node:path'
import type { ProgramSession } from './session'

export const RESUME_FAILURE = 'Could not resume the previous program. Opening a shell.'

async function executable(name: string, path: string): Promise<string | null> {
  const names =
    process.platform === 'win32' && !/\.exe$/i.test(name) ? [name, `${name}.exe`] : [name]
  const candidates = isAbsolute(name)
    ? names
    : path
        .split(delimiter)
        .filter(isAbsolute)
        .flatMap((dir) => names.map((file) => join(dir, file)))
  for (const candidate of candidates) {
    try {
      await access(candidate, constants.X_OK)
      if ((await stat(candidate)).isFile()) {
        return candidate
      }
    } catch {
      /* Continue searching the host PATH. */
    }
  }
  return null
}

// The script is fixed. Positional parameters never become shell source or builtin names.
const RUN = `shell=$1; shift; export SHELL="$shell"; "$@" || printf '%s\\n' '${RESUME_FAILURE}'; exec "$shell" -l`

export async function programLaunch(
  session: ProgramSession,
  shell: string,
  env: Record<string, string>,
  explicit: boolean,
  direct = false
) {
  if (!session.saved) {
    return null
  }
  if (explicit) {
    session.shellReturned()
    return null
  }
  const { argv, cwd } = session.saved
  const command = await executable(argv[0], env.PATH ?? env.Path ?? '')
  if (
    !command ||
    !(await stat(cwd).then(
      (info) => info.isDirectory(),
      () => false
    ))
  ) {
    session.shellReturned()
    return { failed: true as const }
  }
  const args = argv.slice(1)
  return direct || process.platform === 'win32'
    ? { failed: false as const, shellPath: command, shellArgs: args, cwd }
    : {
        failed: false as const,
        shellPath: '/bin/sh',
        shellArgs: ['-c', RUN, 'program-resume', shell, command, ...args],
        cwd
      }
}
