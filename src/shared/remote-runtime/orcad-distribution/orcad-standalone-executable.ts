/** Standalone compiled `karasd` executable names used by zero-Node distribution slots. */
export const KARASD_STANDALONE_POSIX_EXECUTABLE = 'karasd'
export const KARASD_STANDALONE_WINDOWS_EXECUTABLE = 'karasd.exe'

export function orcadStandaloneExecutable(target: string): string {
  return target === 'win32' || target.startsWith('win32-')
    ? KARASD_STANDALONE_WINDOWS_EXECUTABLE
    : KARASD_STANDALONE_POSIX_EXECUTABLE
}
