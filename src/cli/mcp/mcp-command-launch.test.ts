import { describe, expect, it } from 'vitest'
import { prepareMcpCommandLaunch } from './mcp-command-launch'

describe('prepareMcpCommandLaunch KARAS_USER_DATA_PATH boundary', () => {
  it('preserves KARAS_USER_DATA_PATH only for opted-in structured-session launches', () => {
    const server = { command: process.execPath, args: ['server.js'], env: {} }
    const sealedBase = {
      KARAS_STRUCTURED_SESSION: '1',
      KARAS_AGENT_SESSION_ID: 'chat-1',
      KARAS_USER_DATA_PATH: '/custom/karas-profile',
      ELECTRON_RUN_AS_NODE: '1',
      KARAS_MCP_STDIO_TARGET: '{"command":"node"}'
    }

    const bridged = prepareMcpCommandLaunch(server, process.cwd(), {
      platform: 'linux',
      baseEnv: sealedBase,
      preserveUserDataPath: true
    })
    expect(bridged.env.KARAS_USER_DATA_PATH).toBe('/custom/karas-profile')
    expect(bridged.env.KARAS_AGENT_SESSION_ID).toBe('chat-1')
    expect(bridged.env.ELECTRON_RUN_AS_NODE).toBeUndefined()
    expect(bridged.env.KARAS_MCP_STDIO_TARGET).toBeUndefined()

    // Default callers (karas mcp connect / exec) and non-structured shells still strip it.
    expect(
      prepareMcpCommandLaunch(server, process.cwd(), { platform: 'linux', baseEnv: sealedBase }).env
        .KARAS_USER_DATA_PATH
    ).toBeUndefined()
    expect(
      prepareMcpCommandLaunch(server, process.cwd(), {
        platform: 'linux',
        baseEnv: { KARAS_USER_DATA_PATH: '/custom/karas-profile', KARAS_STRUCTURED_SESSION: '' },
        preserveUserDataPath: true
      }).env.KARAS_USER_DATA_PATH
    ).toBeUndefined()
  })

  it('matches structured marker and KARAS_USER_DATA_PATH case-insensitively on Windows', () => {
    const server = { command: 'C:\\node\\node.exe', args: ['server.js'], env: {} }
    const winBase = {
      karas_structured_session: '1',
      karas_user_data_path: 'C:\\Users\\alice\\AppData\\Roaming\\karas-dev',
      karas_mcp_stdio_target_0: 'chunk'
    }

    const kept = prepareMcpCommandLaunch(server, 'C:\\work', {
      platform: 'win32',
      baseEnv: winBase,
      preserveUserDataPath: true
    })
    expect(kept.env.karas_user_data_path).toBe('C:\\Users\\alice\\AppData\\Roaming\\karas-dev')
    expect(kept.env.karas_mcp_stdio_target_0).toBeUndefined()

    const overridden = prepareMcpCommandLaunch(
      { ...server, env: { KARAS_USER_DATA_PATH: 'C:\\explicit\\profile' } },
      'C:\\work',
      { platform: 'win32', baseEnv: winBase, preserveUserDataPath: true }
    )
    expect(overridden.env.KARAS_USER_DATA_PATH).toBe('C:\\explicit\\profile')
    expect(overridden.env.karas_user_data_path).toBeUndefined()
  })
})
