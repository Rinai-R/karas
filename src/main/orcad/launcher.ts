import { createHash } from 'node:crypto'
import { readFileSync, realpathSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'
import { KARASD_SERVER_ENTRY_FILENAME } from '../../shared/remote-runtime/orcad-distribution/orcad-artifacts'
import {
  assertOrcadServerRuntime,
  handoffToBundledOrcad
} from './runtime-launch/orcad-bundled-runtime'
import { KARASD_EXIT_CONFIGURATION } from './serve-startup/orcad-configuration-exit'
import { enableManagedOrcadCompileCache } from './runtime-launch/orcad-compile-cache'

declare const KARASD_SERVER_SHA256: string

let loadServer: (() => void) | undefined

try {
  if (!handoffToBundledOrcad()) {
    assertOrcadServerRuntime()
    const entry = realpathSync(process.argv[1] ?? __filename)
    const server = join(dirname(entry), KARASD_SERVER_ENTRY_FILENAME)
    if (createHash('sha256').update(readFileSync(server)).digest('hex') !== KARASD_SERVER_SHA256) {
      throw new Error('The Karas server does not match its launcher')
    }
    loadServer = () => {
      enableManagedOrcadCompileCache(dirname(entry))
      createRequire(entry)(server)
    }
  }
} catch (error) {
  console.error('karasd: failed to launch:', error)
  process.exit(KARASD_EXIT_CONFIGURATION)
}

loadServer?.()
