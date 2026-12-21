import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { parse } from 'yaml'

const root = resolve(import.meta.dirname, '../../../..')
const workflow = parse(readFileSync(join(root, '.github/workflows/release.yml'), 'utf8'))
const combine = workflow.jobs.publish.steps.find(
  (step) => step.name === 'Verify and combine checksums'
).run
const signer = join(root, 'config/scripts/desktop-distribution/macos/with-signing-keychain.sh')
const mac = ['karas-macos-arm64.dmg', 'karas-macos-arm64.zip']
const android = ['karas-android-arm64.apk']

function workspace({ onTestFinished }) {
  const dir = mkdtempSync(join(tmpdir(), 'karas-release-'))
  onTestFinished(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

function checksum(file) {
  return `${createHash('sha256').update(file).digest('hex')}  ${file}\n`
}

function download(dir, files) {
  mkdirSync(dir, { recursive: true })
  for (const file of files) {
    writeFileSync(join(dir, file), file)
  }
  writeFileSync(join(dir, 'SHA256SUMS.txt'), files.map(checksum).join(''))
}

function collect(cwd) {
  return spawnSync('/bin/bash', ['-eo', 'pipefail', '-c', combine], { cwd, encoding: 'utf8' })
}

describe.skipIf(process.platform === 'win32')('self-signed releases', () => {
  // download-artifact v8 extracts a single match directly into the requested directory.
  for (const { name, files } of [
    { name: 'macOS', files: mac },
    { name: 'Android', files: android },
    { name: 'both', files: [...mac, ...android] }
  ]) {
    it(`publishes exactly the verified assets for ${name}`, (context) => {
      const cwd = workspace(context)
      const packages = join(cwd, 'packages')
      if (name === 'both') {
        download(join(packages, 'karas-macos-arm64'), mac)
        download(join(packages, 'karas-android-arm64'), android)
      } else {
        download(packages, files)
      }
      const result = collect(cwd)
      expect(result.status, result.stderr).toBe(0)
      const release = join(cwd, 'release')
      expect(readdirSync(release).sort()).toEqual(['SHA256SUMS.txt', ...files].sort())
      const manifest = readFileSync(join(release, 'SHA256SUMS.txt'), 'utf8')
      expect(manifest.trimEnd().split('\n').sort()).toEqual(
        files.map((file) => checksum(file).trimEnd()).sort()
      )
      for (const file of files) {
        expect(readFileSync(join(release, file), 'utf8')).toBe(file)
      }
    })
  }

  it('rejects a modified APK before adding it to the release', (context) => {
    const cwd = workspace(context)
    const packages = join(cwd, 'packages')
    download(packages, android)
    writeFileSync(join(packages, android[0]), 'modified')
    expect(collect(cwd).status).toBeGreaterThan(0)
    expect(readdirSync(join(cwd, 'release'))).not.toContain(android[0])
  })

  for (const input of ['MAC_SELF_SIGNED_P12_BASE64', 'MAC_SELF_SIGNED_P12_PASSWORD']) {
    it(`fails before invoking the child with only ${input}`, (context) => {
      const cwd = workspace(context)
      const result = spawnSync('/bin/bash', [signer, 'touch', 'child-ran'], {
        cwd,
        env: { PATH: process.env.PATH, RUNNER_TEMP: cwd, [input]: 'example' },
        encoding: 'utf8'
      })
      expect(result.status, result.stderr).toBeGreaterThan(0)
      expect(readdirSync(cwd)).toEqual([])
    })
  }
})
