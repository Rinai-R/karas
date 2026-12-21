import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import { stringify } from 'yaml'
import {
  buildTwinR2Keys,
  verifyAppUpdateYmlContent,
  verifyAsarPackageJson
} from './verify-windows-azure-twin.mjs'
import {
  readWindowsSigningProvider,
  stripNonWindowsSigningProvider
} from '../../../../src/main/telemetry/signing-provider'

const require = createRequire(import.meta.url)
const builderConfig = require('../../../electron-builder.config.cjs')
const { buildElectronBuilderExtraMetadata } = require('./windows-pe-short-version.cjs')

const tempDirs = []

afterEach(() => {
  while (tempDirs.length > 0) {
    rmSync(tempDirs.pop(), { recursive: true, force: true })
  }
})

describe('verify-windows-azure-twin', () => {
  const stableUpdate = {
    ...builderConfig.publish,
    publisherName: builderConfig.win.signtoolOptions.publisherName
  }

  it('accepts the stable Windows update target and both publishers from electron-builder', () => {
    expect(verifyAppUpdateYmlContent(stringify(stableUpdate))).toMatchObject({
      provider: 'github',
      owner: 'Rinai-R',
      repo: 'orca',
      publisherName: ['SignPath Foundation', 'Lovecast Inc. d/b/a Stably AI']
    })
  })

  it.each([
    { provider: 'generic' },
    { owner: 'karas' },
    { repo: 'karas' },
    { owner: 'karas', repo: 'karas' }
  ])('rejects an unexpected Windows update target %j', (target) => {
    const yaml = stringify({ ...stableUpdate, ...target })
    expect(() => verifyAppUpdateYmlContent(yaml)).toThrow(/unexpected publish target/)
  })

  it('rejects a Windows update without the SignPath bridge publisher', () => {
    const yaml = stringify({ ...stableUpdate, publisherName: ['Lovecast Inc. d/b/a Stably AI'] })
    expect(() => verifyAppUpdateYmlContent(yaml)).toThrow(/publisherName mismatch/)
  })

  it('computes isolated R2 paths and rejects non-stable release tags', () => {
    expect(buildTwinR2Keys({ mode: 'release', tag: 'v1.4.311' })).toEqual({
      exeName: 'karas-windows-setup.exe',
      versionedExeKey: 'releases/v1.4.311/azure/karas-windows-setup.exe',
      latestExeKey: 'latest/azure/karas-windows-setup.exe',
      versionedMetaKey: 'releases/v1.4.311/azure/release.json',
      latestMetaKey: 'latest/azure/release.json'
    })

    expect(buildTwinR2Keys({ mode: 'test', runId: '49252973114' })).toEqual({
      exeName: 'karas-windows-setup.exe',
      versionedExeKey: 'test/azure-twin/49252973114/karas-windows-setup.exe',
      latestExeKey: null,
      versionedMetaKey: 'test/azure-twin/49252973114/metadata.json',
      latestMetaKey: null
    })

    expect(() => buildTwinR2Keys({ mode: 'release', tag: 'v1.4.311-rc.1' })).toThrow(
      /non-stable release tag/
    )
  })

  it('round-trips build-time orcaSigningProvider metadata and strips spoofed caller values off Windows', async () => {
    const azureMeta = buildElectronBuilderExtraMetadata({
      packageVersion: '1.4.311',
      isWindowsBuild: true,
      windowsSigningProvider: 'azure'
    })
    expect(azureMeta.orcaSigningProvider).toBe('azure')
    expect(
      verifyAsarPackageJson(
        { version: '1.4.311', ...azureMeta },
        { expectedVersion: '1.4.311', expectedSigningProvider: 'azure' }
      ).orcaSigningProvider
    ).toBe('azure')

    expect(
      buildElectronBuilderExtraMetadata({
        packageVersion: '1.4.311',
        isWindowsBuild: true,
        windowsSigningProvider: 'signpath'
      }).orcaSigningProvider
    ).toBe('signpath')

    expect(
      buildElectronBuilderExtraMetadata({
        packageVersion: '1.4.311',
        isWindowsBuild: true
      }).orcaSigningProvider
    ).toBe('unsigned')

    expect(
      buildElectronBuilderExtraMetadata({
        packageVersion: '1.4.311',
        isWindowsBuild: false,
        windowsSigningProvider: 'azure'
      }).orcaSigningProvider
    ).toBeUndefined()

    expect(() =>
      buildElectronBuilderExtraMetadata({
        packageVersion: '1.4.311',
        isWindowsBuild: true,
        windowsSigningProvider: 'bogus'
      })
    ).toThrow(/Invalid KARAS_WINDOWS_SIGNING_PROVIDER/)

    const dir = mkdtempSync(join(tmpdir(), 'karas-signing-provider-'))
    tempDirs.push(dir)
    mkdirSync(dir, { recursive: true })
    writeFileSync(join(dir, 'package.json'), JSON.stringify({ orcaSigningProvider: 'azure' }))

    expect(await readWindowsSigningProvider({ platform: 'win32', appPath: dir })).toBe('azure')
    expect(await readWindowsSigningProvider({ platform: 'darwin', appPath: dir })).toBeUndefined()
    expect(await readWindowsSigningProvider({ platform: 'linux', appPath: dir })).toBeUndefined()

    writeFileSync(join(dir, 'package.json'), JSON.stringify({}))
    expect(await readWindowsSigningProvider({ platform: 'win32', appPath: dir })).toBe('unsigned')

    expect(
      'signing_provider' in stripNonWindowsSigningProvider({ signing_provider: 'azure' }, 'darwin')
    ).toBe(false)
    expect(
      'signing_provider' in stripNonWindowsSigningProvider({ signing_provider: 'azure' }, 'linux')
    ).toBe(false)
    expect(
      stripNonWindowsSigningProvider({ signing_provider: 'azure' }, 'win32').signing_provider
    ).toBe('azure')
  })
})
