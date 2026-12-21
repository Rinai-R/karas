// A provider scans an entire plugin or skills folder. Only hand it a private, immutable selection.
import { createHash } from 'node:crypto'
import { lstat, mkdir, mkdtemp, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import type { NativeChatSkillRoot } from '../native-chat-skill-roots'
import {
  NATIVE_CHAT_OPEN_UI_SKILL_NAME,
  NATIVE_CHAT_VISUALS_SKILL_NAME,
  nativeChatVisualsPluginSources
} from './native-chat-visuals-skill-location'

export type NativeChatVisualsSettings = { html: boolean; openUi: boolean }
type SkillSet = NativeChatSkillRoot & NativeChatVisualsSettings
const pending = new Map<string, Promise<SkillSet | null>>()
const manifest = '.claude-plugin/plugin.json'
const htmlSkill = `skills/${NATIVE_CHAT_VISUALS_SKILL_NAME}/SKILL.md`
const openUiSkill = `skills/${NATIVE_CHAT_OPEN_UI_SKILL_NAME}/SKILL.md`

// All relative names are constants. Check each component before reading through it.
async function resource(root: string, name: string): Promise<string | null> {
  let path = root
  for (const part of name.split('/')) {
    if (!(await lstat(path)).isDirectory()) {
      return null
    }
    path = join(path, part)
  }
  return (await lstat(path)).isFile() ? readFile(path, 'utf8') : null
}

async function pluginFiles(source: string, enabled: NativeChatVisualsSettings) {
  const plugin = await resource(source, manifest)
  if (!plugin) {
    return null
  }
  const { name, version, description } = JSON.parse(plugin)
  if (![name, version, description].every((value) => typeof value === 'string' && value)) {
    return null
  }
  const [html, openUi] = await Promise.all([
    enabled.html ? resource(source, htmlSkill).catch(() => null) : null,
    enabled.openUi === true ? resource(source, openUiSkill).catch(() => null) : null
  ])
  if (!html && !openUi) {
    return null
  }
  const files = new Map<string, string>()
  const summary = !openUi
    ? description
    : html
      ? 'Use OpenUI for cards, charts and forms, and HTML for free-form canvases, prototypes and screenshot collages.'
      : 'Show structured cards, charts and forms in this Karas chat with OpenUI.'
  files.set(manifest, `${JSON.stringify({ name, version, description: summary }, null, 2)}\n`)
  if (html) {
    files.set(
      htmlSkill,
      openUi
        ? html.replace(
            /^description:.*(?:\r?\n[ \t]+.*)*/m,
            'description: Show a free-form HTML canvas, prototype or screenshot collage in this Karas chat. Use OpenUI for structured cards, charts and forms.'
          )
        : html
    )
  }
  if (openUi) {
    files.set(openUiSkill, openUi)
  }
  return files
}

async function verify(root: string, files: Map<string, string>): Promise<boolean> {
  const remaining = new Set(files.keys())
  async function visit(path: string, prefix: string): Promise<boolean> {
    if (!(await lstat(path)).isDirectory()) {
      return false
    }
    for (const entry of await readdir(path, { withFileTypes: true })) {
      const key = prefix + entry.name
      const child = join(path, entry.name)
      if (entry.isDirectory()) {
        const nested = `${key}/`
        if (
          ![...files.keys()].some((name) => name.startsWith(nested)) ||
          !(await visit(child, nested))
        ) {
          return false
        }
      } else if (
        !entry.isFile() ||
        !remaining.delete(key) ||
        (await readFile(child, 'utf8')) !== files.get(key)
      ) {
        return false
      }
    }
    return true
  }
  return (await visit(root, '')) && remaining.size === 0
}

async function publish(
  stateDirectory: string,
  files: Map<string, string>
): Promise<SkillSet | null> {
  const parent = join(stateDirectory, 'native-chat-plugins')
  await mkdir(parent, { recursive: true, mode: 0o700 })
  const stat = await lstat(parent)
  if (!stat.isDirectory() || (process.platform !== 'win32' && (stat.mode & 0o077) !== 0)) {
    return null
  }
  const digest = createHash('sha256')
    .update(JSON.stringify([...files]))
    .digest('hex')
  const pluginDir = join(parent, `v1-${digest}`)
  const exists = await lstat(pluginDir).catch((error: NodeJS.ErrnoException) => {
    if (error.code !== 'ENOENT') {
      throw error
    }
    return null
  })
  if (!exists) {
    const staging = await mkdtemp(join(parent, '.stage-'))
    try {
      for (const [name, text] of files) {
        const path = join(staging, name)
        await mkdir(dirname(path), { recursive: true, mode: 0o700 })
        await writeFile(path, text, { mode: 0o600, flag: 'wx' })
      }
      // Another host process may have published the same selection first. Verify its copy below.
      await rename(staging, pluginDir).catch((error: NodeJS.ErrnoException) => {
        if (error.code !== 'EEXIST' && error.code !== 'ENOTEMPTY') {
          throw error
        }
      })
    } finally {
      await rm(staging, { recursive: true, force: true })
    }
  }
  if (!(await verify(pluginDir, files))) {
    return null
  }
  return {
    pluginDir,
    skillsRoot: join(pluginDir, 'skills'),
    html: files.has(htmlSkill),
    openUi: files.has(openUiSkill)
  }
}

/** Revalidate on reuse. Never fall back to the distribution directory on a failed copy. */
export async function enabledNativeChatVisualsSkill(
  stateDirectory: string,
  enabled: NativeChatVisualsSettings,
  sources?: readonly string[]
): Promise<SkillSet | null> {
  if (!enabled.html && enabled.openUi !== true) {
    return null
  }
  const key = JSON.stringify([stateDirectory, enabled.html, enabled.openUi, sources])
  const existing = pending.get(key)
  if (existing) {
    return existing
  }
  const prepare = async (): Promise<SkillSet | null> => {
    for (const source of sources ?? nativeChatVisualsPluginSources()) {
      const files = await pluginFiles(source, enabled).catch(() => null)
      if (files) {
        return publish(stateDirectory, files)
      }
    }
    return null
  }
  const result = prepare()
    .catch(() => null)
    .finally(() => pending.delete(key))
  pending.set(key, result)
  return result
}
