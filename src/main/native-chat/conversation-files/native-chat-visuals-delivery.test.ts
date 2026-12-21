import { cp, mkdir, mkdtemp, readFile, readdir, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { nativeChatScratchFolderFor, nativeChatScratchRootFor } from './native-chat-scratch-folder'
import {
  createNativeChatVisualsDelivery,
  nativeChatOpenUiSection,
  nativeChatVisualsSection,
  withNativeChatVisualsEnv
} from './native-chat-visuals-delivery'
import type { NativeChatVisualsSettings } from './native-chat-visuals-skill-set'

const source = join(__dirname, '../../../..', 'resources/native-chat-visuals')
const inherited = {
  PATH: '/bin',
  KARAS_CHAT_SCRATCH_DIR: '/another-chat',
  KARAS_CHAT_VISUALS_DIR: '/legacy-chat'
}
let stateDirectory: string

beforeEach(async () => {
  stateDirectory = await mkdtemp(join(tmpdir(), 'karas-visual-delivery-'))
})

afterEach(async () => {
  await rm(stateDirectory, { recursive: true, force: true })
})

function delivery(settings: NativeChatVisualsSettings, sources = [source]) {
  return createNativeChatVisualsDelivery({
    stateDirectory,
    settings: () => settings,
    sources,
    logger: { warn: vi.fn(), error: vi.fn() }
  })
}

it.each([
  { html: false, openUi: false, names: [] },
  { html: true, openUi: false, names: ['karas-chat-visuals'] },
  { html: false, openUi: true, names: ['karas-openui'] },
  { html: true, openUi: true, names: ['karas-chat-visuals', 'karas-openui'] }
])(
  'isolates the plugin, instructions and scratch env for HTML=$html OpenUI=$openUi',
  async ({ html, openUi, names }) => {
    const launch = await delivery({ html, openUi })('session')
    const env = withNativeChatVisualsEnv(inherited, launch)
    const folder = nativeChatScratchFolderFor(stateDirectory, 'session')
    expect(env).toEqual(html ? { PATH: '/bin', KARAS_CHAT_SCRATCH_DIR: folder } : { PATH: '/bin' })
    if (html) {
      expect(await readdir(folder)).toEqual([])
    } else {
      expect(await readdir(stateDirectory)).not.toContain('chat-scratch')
    }
    if (!names.length) {
      expect(launch).toBeNull()
      expect(await readdir(stateDirectory)).toEqual([])
      return
    }
    if (!launch?.skill) {
      throw new Error('Missing selected skills')
    }
    const { pluginDir, skillsRoot } = launch.skill
    expect(pluginDir).not.toBe(source)
    expect(skillsRoot).toBe(join(pluginDir, 'skills'))
    expect((await readdir(skillsRoot)).sort()).toEqual(names)
    const manifest = JSON.parse(
      await readFile(join(pluginDir, '.claude-plugin/plugin.json'), 'utf8')
    )
    expect(manifest.description.includes('OpenUI')).toBe(openUi)
    if (html) {
      const skill = await readFile(join(skillsRoot, 'karas-chat-visuals/SKILL.md'), 'utf8')
      expect(skill.includes('OpenUI')).toBe(openUi)
      expect(skill).toContain('KARAS_CHAT_SCRATCH_DIR')
    }
    const section = nativeChatVisualsSection(launch, 'shared')
    expect(section.includes('```openui')).toBe(openUi)
    expect(section.includes(folder)).toBe(html)
    expect(nativeChatVisualsSection(launch, 'direct', true)).toBe('')
    if (openUi) {
      const file = join(skillsRoot, 'karas-openui/SKILL.md')
      expect(section).toContain(file)
      expect(await readFile(file, 'utf8')).toContain('name: karas-openui')
    } else {
      // The test checkout or OS temp directory can itself be named after OpenUI.
      expect(section.replaceAll(stateDirectory, '')).not.toMatch(/openui/i)
    }
  }
)

it('keeps old launches isolated across setting changes and HTML-ineligible agents', async () => {
  const settings = { html: true, openUi: true }
  const prepare = delivery(settings)
  const [both, cards] = await Promise.all([prepare('first'), prepare('second', false)])
  settings.openUi = false
  const html = await prepare('third')
  expect(cards?.folder).toBeUndefined()
  expect(await readdir(cards!.skill!.skillsRoot)).toEqual(['karas-openui'])
  expect(await readdir(html!.skill!.skillsRoot)).toEqual(['karas-chat-visuals'])
  expect((await readdir(both!.skill!.skillsRoot)).sort()).toEqual([
    'karas-chat-visuals',
    'karas-openui'
  ])
  expect(await prepare('fourth', false)).toBeNull()
})

it('keeps OpenUI without granting HTML access after scratch setup fails', async () => {
  await writeFile(nativeChatScratchRootFor(stateDirectory), 'blocked')
  const launch = await delivery({ html: true, openUi: true })('session')
  expect(await readdir(launch!.skill!.skillsRoot)).toEqual(['karas-openui'])
  expect(launch?.folder).toBeUndefined()
  expect(nativeChatOpenUiSection(launch, true)).toBeUndefined()
  expect(await delivery({ html: true, openUi: false })('html')).toBeNull()
})

it('keeps HTML when only the OpenUI resource is missing', async () => {
  const incomplete = join(stateDirectory, 'incomplete')
  await cp(source, incomplete, { recursive: true })
  await rm(join(incomplete, 'skills/karas-openui'), { recursive: true })
  const launch = await delivery({ html: true, openUi: true }, [incomplete])('session')
  expect(await readdir(launch!.skill!.skillsRoot)).toEqual(['karas-chat-visuals'])
  expect(launch?.folder).toBe(nativeChatScratchFolderFor(stateDirectory, 'session'))
  expect(nativeChatOpenUiSection(launch, true)).toContain('```openui')
})

it('keeps a short self-contained fallback when publishing the plugin fails', async () => {
  await writeFile(join(stateDirectory, 'native-chat-plugins'), 'blocked')
  const launch = await delivery({ html: true, openUi: true })('session')
  expect(launch).toEqual({ skill: null, openUi: { file: null } })
  const section = nativeChatOpenUiSection(launch, true)
  expect(section).toContain('```openui\nroot = Card(')
  expect(section).not.toMatch(/SKILL\.md|SCRATCH_DIR/)
  expect(await readdir(stateDirectory)).toEqual(['native-chat-plugins'])
})

it('rejects a cached plugin with an extra skill or a redirected skills folder', async () => {
  const prepare = delivery({ html: true, openUi: false })
  const first = await prepare('first')
  const root = first!.skill!.skillsRoot
  await mkdir(join(root, 'other-skill'))
  expect(await prepare('second')).toBeNull()
  await rm(root, { recursive: true })
  await symlink(join(source, 'skills'), root, 'junction')
  expect(await prepare('third')).toBeNull()
})
