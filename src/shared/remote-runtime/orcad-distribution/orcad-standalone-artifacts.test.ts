import { expect, it } from 'vitest'
import {
  KARASD_LAUNCHER_FILENAME,
  KARASD_NATIVE_CHAT_VISUALS_ARTIFACTS,
  KARASD_RIPGREP_LICENSE_ARTIFACTS,
  KARASD_SERVER_ENTRY_FILENAME,
  KARASD_WINDOWS_REGISTRY_FILENAME,
  orcadArtifactFilenames,
  orcadRipgrepArtifact,
  orcadTemplateCommonFilenames,
  orcadTemplatePackagedRipgrep
} from './orcad-artifacts'
import {
  orcadStandaloneTargetNativeArtifacts,
  orcadStandaloneTemplateCommonFilenames
} from './orcad-standalone-artifacts'

function rootWorkerEntries(filenames: string[]): string[] {
  return filenames.filter((name) => !name.includes('/') && name.endsWith('.js')).sort()
}

// A misnamed or missing entry here only surfaces as "entry not found" when a worker
// first spawns on a remote host (#54917: the list named computer-use-sidecar-entry.js,
// which no build emits; the bundles emit computer-sidecar.js).
it('standalone slots ship exactly the Node slots’ worker entries', () => {
  const nodeWorkers = rootWorkerEntries(orcadTemplateCommonFilenames([])).filter(
    // The compiled karasd binary replaces the launcher and server bundles.
    (name) => name !== KARASD_LAUNCHER_FILENAME && name !== KARASD_SERVER_ENTRY_FILENAME
  )
  expect(rootWorkerEntries(orcadStandaloneTemplateCommonFilenames([]))).toEqual(nodeWorkers)
})

// The build stages resources/licenses/ripgrep verbatim; a stale name here (the list
// used to declare ripgrep/licenses/COPYING) breaks full artifact hashing at build time.
it('standalone slots list exactly the staged ripgrep license files', () => {
  expect(
    orcadStandaloneTemplateCommonFilenames([]).filter((name) =>
      name.startsWith('ripgrep/licenses/')
    )
  ).toEqual([...KARASD_RIPGREP_LICENSE_ARTIFACTS])
})

// Same staging, same risk: the list used to declare native-chat-visuals/*.png files
// that no longer exist in resources/native-chat-visuals.
it('standalone slots list exactly the staged native-chat-visuals files', () => {
  expect(
    orcadStandaloneTemplateCommonFilenames([]).filter((name) =>
      name.startsWith('native-chat-visuals/')
    )
  ).toEqual([...KARASD_NATIVE_CHAT_VISUALS_ARTIFACTS])
})

// Desktop packaging deduplicates ripgrep in every template; a schema-6 standalone
// manifest must stay referenceable or the post-compaction verify refuses the app.
it('accepts packaged ripgrep references for schema 5 and standalone schema 6', () => {
  for (const schemaVersion of [5, 6]) {
    expect(orcadTemplatePackagedRipgrep(schemaVersion, 'darwin-arm64', true)).toBe(
      orcadRipgrepArtifact('darwin-arm64')
    )
  }
  expect(() => orcadTemplatePackagedRipgrep(3, 'darwin-arm64', true)).toThrow(
    /Invalid packaged ripgrep/
  )
})

// Its readers (WSL install check, managed policy, PATH) only resolve the staged binding in a slot.
it('every Windows slot carries the registry binding, so a build or install without it fails', () => {
  for (const target of ['win32-x64', 'win32-arm64']) {
    expect(orcadArtifactFilenames(target, [])).toContain(KARASD_WINDOWS_REGISTRY_FILENAME)
    expect(orcadStandaloneTargetNativeArtifacts(target)).toContain(KARASD_WINDOWS_REGISTRY_FILENAME)
  }
  expect(orcadArtifactFilenames('linux-x64-glibc', [])).not.toContain(
    KARASD_WINDOWS_REGISTRY_FILENAME
  )
})
