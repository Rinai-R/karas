import { describe, expect, it } from 'vitest'
import {
  NATIVE_CHAT_SCRATCH_DIR_ENV,
  type NativeChatVisualsLaunch
} from '../../native-chat/conversation-files/native-chat-visuals-delivery'
import type { AcpLaunchSpec } from './acp-launch-contract'
import { acpLaunchSpecFor } from './acp-launch-registry'
import {
  acpInstructionsWithVisuals,
  acpOpenUiPrompt,
  acpVisualsLaunch
} from './acp-visuals-instructions'

const skill = { pluginDir: '/private/plugin', skillsRoot: '/private/plugin/skills' }
const folder = '/private/scratch/chat'
const openUi = { file: '/private/plugin/skills/openui/SKILL.md' }

async function prepare(spec: AcpLaunchSpec, visuals: NativeChatVisualsLaunch, rootLoaded = false) {
  const delivered = await acpInstructionsWithVisuals(
    spec,
    { dataDirectory: '/private/data' },
    { sessionId: 'chat', text: null, env: {}, cwd: '/workspace' },
    visuals,
    rootLoaded
  )
  return acpVisualsLaunch(spec, delivered, visuals, rootLoaded)
}

describe('ACP visual delivery channels', () => {
  it('keeps a shared tool prompt per chat even without a skill or HTML folder', async () => {
    const { fields, applyEnv } = await prepare(acpLaunchSpecFor('hermes')!, {
      skill: null,
      openUi: { file: null }
    })
    expect(fields.sharedToolVisualsPrompt).toContain('```openui\nroot = Card(')
    expect(fields.sharedToolVisualsPrompt).not.toContain('HTML')
    expect(fields.additionalDirectories).toBeUndefined()
    expect(applyEnv({ [NATIVE_CHAT_SCRATCH_DIR_ENV]: '/old' })).toEqual({})
    expect(acpOpenUiPrompt(fields, false, 'chat', () => true)?.()).toBeUndefined()
  })

  it('retains shared HTML scratch instructions without any OpenUI text when disabled', async () => {
    const { fields, cliDirs, applyEnv } = await prepare(acpLaunchSpecFor('hermes')!, {
      skill,
      folder
    })
    expect(fields.sharedToolVisualsPrompt).toContain(folder)
    expect(fields.sharedToolVisualsPrompt).not.toMatch(/openui/i)
    expect(cliDirs).toBeUndefined()
    expect(applyEnv({})[NATIVE_CHAT_SCRATCH_DIR_ENV]).toBe(folder)
    expect(acpOpenUiPrompt(fields, false, 'chat', () => false)?.()).toBeUndefined()
  })

  it('keeps a loaded HTML skill and adds only missing OpenUI guidance', async () => {
    const { fields, applyEnv } = await prepare(
      acpLaunchSpecFor('grok')!,
      { skill, folder, openUi: { file: null } },
      true
    )
    expect(fields.sessionMeta?.rules).toContain('```openui\nroot = Card(')
    expect(fields.sessionMeta?.rules).not.toContain('HTML')
    expect(applyEnv({})[NATIVE_CHAT_SCRATCH_DIR_ENV]).toBe(folder)
    expect(acpOpenUiPrompt(fields, false, 'chat', () => true)?.()).toBeUndefined()
  })

  it('falls back when a shared server refuses optional metadata without inventing a resume path', async () => {
    const { fields } = await prepare(acpLaunchSpecFor('antigravity')!, { skill, openUi })
    expect(JSON.stringify(fields.sessionMeta)).toContain(openUi.file)
    expect(fields.resumeSessionMeta).toBeUndefined()
    expect(acpOpenUiPrompt(fields, false, 'chat', () => true)?.()).toBeUndefined()
    expect(acpOpenUiPrompt(fields, true, 'chat', () => true)?.()).toContain(openUi.file)
  })

  it.each(['cursor', 'gemini'] as const)('leaves %s workspace rules untouched', async (agent) => {
    const { fields } = await prepare(acpLaunchSpecFor(agent)!, { skill, openUi })
    expect(fields.aroundSessionOpen).toBeUndefined()
    const take = acpOpenUiPrompt(fields, false, 'chat', () => true)
    expect(take?.()).toContain(openUi.file)
    expect(take?.()).toBeUndefined()
  })

  it('keeps prompt guidance available after a failed instruction launch without granting scratch access', async () => {
    const spec = {
      ...acpLaunchSpecFor('grok')!,
      instructions: { eachStart: true, launch: async () => null }
    }
    const { fields, cliDirs, applyEnv } = await prepare(spec, { skill, folder, openUi })
    expect(cliDirs).toBeUndefined()
    expect(applyEnv({})[NATIVE_CHAT_SCRATCH_DIR_ENV]).toBeUndefined()
    expect(acpOpenUiPrompt(fields, false, 'chat', () => true)?.()).toContain(openUi.file)
  })

  it('suppresses an undelivered skill when the switch turns off or the run is restricted', async () => {
    const { fields } = await prepare(acpLaunchSpecFor('cursor')!, { skill, openUi })
    expect(acpOpenUiPrompt(fields, false, 'chat', () => false)?.()).toBeUndefined()
    for (const mode of [{ allowUserOverrides: false }, { toolFree: { cwd: '/empty' } }]) {
      const take = acpOpenUiPrompt({ ...fields, ...mode }, false, 'chat', () => true)
      expect(take?.()).toBeUndefined()
    }
  })
})
