import { createHash } from 'node:crypto'
import { readFileSync, realpathSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'
import { KARASD_LAUNCHER_FILENAME, KARASD_SERVER_ENTRY_FILENAME } from './orcad-artifacts'
import {
  KARASD_STANDALONE_POSIX_EXECUTABLE,
  KARASD_STANDALONE_WINDOWS_EXECUTABLE
} from './orcad-standalone-executable'

export const KARASD_BUILD_HASH_LENGTH = 16
export const KARASD_BUILD_HASH_FILENAME = '.build-hash'

const BUILD_HASH_RE = /^[0-9a-f]{16}$/

/** The launcher embeds its server digest, keeping the hash older clients calculate. */
export function hashOrcadLauncher(entryPath: string): string {
  const dir = dirname(entryPath)
  const candidates =
    basename(entryPath) === KARASD_LAUNCHER_FILENAME
      ? [
          join(dir, KARASD_STANDALONE_POSIX_EXECUTABLE),
          join(dir, KARASD_STANDALONE_WINDOWS_EXECUTABLE),
          entryPath
        ]
      : [entryPath]
  let entry: string | undefined
  let lastError: unknown
  for (const candidate of candidates) {
    try {
      entry = realpathSync(candidate)
      break
    } catch (error) {
      lastError = error
    }
  }
  if (entry === undefined) {
    throw lastError
  }
  const entryName = basename(entry)
  const isStandalone =
    entryName === KARASD_STANDALONE_POSIX_EXECUTABLE ||
    entryName === KARASD_STANDALONE_WINDOWS_EXECUTABLE
  const launcher =
    entryName === KARASD_SERVER_ENTRY_FILENAME
      ? join(dirname(entry), KARASD_LAUNCHER_FILENAME)
      : entry
  const hashFile = join(dirname(entry), KARASD_BUILD_HASH_FILENAME)
  const filesToRead = isStandalone ? [hashFile, launcher] : [launcher]
  for (const file of filesToRead) {
    try {
      const content = readFileSync(file)
      if (file === hashFile) {
        const precomputed = content.toString('utf8').trim().toLowerCase()
        if (BUILD_HASH_RE.test(precomputed)) {
          return precomputed
        }
        continue
      }
      return createHash('sha256').update(content).digest('hex').slice(0, KARASD_BUILD_HASH_LENGTH)
    } catch (error) {
      if (file === launcher) {
        throw error
      }
    }
  }
  throw lastError
}
