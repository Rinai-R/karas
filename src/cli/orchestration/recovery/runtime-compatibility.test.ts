import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  resolveCompatibilityCliCommand,
  resolvePackagedWindowsCompatibilityCommand
} from './runtime-compatibility'

afterEach(() => {
  vi.unstubAllEnvs()
})

describe('resolvePackagedWindowsCompatibilityCommand', () => {
  it('accepts the packaged launcher path a shared tool process publishes', () => {
    vi.stubEnv('KARAS_WINDOWS_PACKAGED_CLI_LAUNCHER', '1')
    vi.stubEnv(
      'KARAS_CLI_COMMAND',
      'C:\\Users\\alice\\AppData\\Local\\Programs\\karas\\resources\\bin\\karas.exe'
    )
    expect(resolvePackagedWindowsCompatibilityCommand()).toBe('karas')
  })

  it('accepts a POSIX karas-ide path', () => {
    vi.stubEnv('KARAS_WINDOWS_PACKAGED_CLI_LAUNCHER', '1')
    vi.stubEnv('KARAS_CLI_COMMAND', '/opt/karas-karas/karas-ide')
    expect(resolvePackagedWindowsCompatibilityCommand()).toBe('karas-ide')
  })

  it('accepts mixed-case Windows executable basenames', () => {
    vi.stubEnv('KARAS_WINDOWS_PACKAGED_CLI_LAUNCHER', '1')
    vi.stubEnv('KARAS_CLI_COMMAND', 'C:\\Program Files\\Karas\\resources\\bin\\Karas.exe')
    expect(resolvePackagedWindowsCompatibilityCommand()).toBe('karas')
  })

  it('still refuses anything that is not the Karas launcher', () => {
    vi.stubEnv('KARAS_WINDOWS_PACKAGED_CLI_LAUNCHER', '1')
    vi.stubEnv('KARAS_CLI_COMMAND', 'C:\\Tools\\karas-dev.exe')
    expect(() => resolvePackagedWindowsCompatibilityCommand()).toThrow(
      'did not provide a valid resume command'
    )
  })
})

describe('resolveCompatibilityCliCommand', () => {
  it('names a dev launcher path as karas-dev', () => {
    vi.stubEnv('KARAS_CLI_COMMAND', '/home/alice/karas/out/karas-dev')
    expect(resolveCompatibilityCliCommand()).toBe('karas-dev')
  })
})
