// Best-effort visual setup must never prevent chat startup.

import { lstat, mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import type { StructuredAgentSessionLogger } from '../agent-session-wire/host/structured-agent-session-logger'
import type { NativeChatSkillRoot } from '../native-chat-skill-roots'
import { nativeChatScratchFolderFor, nativeChatScratchRootFor } from './native-chat-scratch-folder'
import {
  NATIVE_CHAT_OPEN_UI_SKILL_NAME,
  NATIVE_CHAT_VISUALS_SKILL_NAME
} from './native-chat-visuals-skill-location'
import {
  enabledNativeChatVisualsSkill,
  type NativeChatVisualsSettings
} from './native-chat-visuals-skill-set'
import {
  LEGACY_NATIVE_CHAT_VISUALS_DIR_ENV,
  NATIVE_CHAT_SCRATCH_DIR_ENV
} from './native-chat-scratch-env'

export { LEGACY_NATIVE_CHAT_VISUALS_DIR_ENV, NATIVE_CHAT_SCRATCH_DIR_ENV }

export type NativeChatVisualsLaunch = {
  folder?: string
  skill: NativeChatSkillRoot | null
  /** A missing resource can still be taught inline. */
  openUi?: { file: string | null }
}

export type PrepareNativeChatVisuals = (
  sessionId: string,
  allowHtml?: boolean
) => Promise<NativeChatVisualsLaunch | null>

export function createNativeChatVisualsDelivery(deps: {
  settings: () => NativeChatVisualsSettings
  stateDirectory: string
  logger: StructuredAgentSessionLogger
  sources?: readonly string[]
}): PrepareNativeChatVisuals {
  return async (sessionId, allowHtml = true) => {
    const { html, openUi } = deps.settings()
    const enabled = { html: allowHtml && html, openUi: openUi === true }
    if (!enabled.html && !enabled.openUi) {
      return null
    }
    const { stateDirectory, sources } = deps
    let skill = await enabledNativeChatVisualsSkill(stateDirectory, enabled, sources)
    if ((enabled.html && !skill?.html) || (enabled.openUi && !skill?.openUi)) {
      deps.logger.warn('native-chat skill could not be prepared', {
        scope: 'nativeChatVisuals.skill',
        sessionId
      })
    }
    let folder: string | undefined
    if (skill?.html) {
      try {
        const root = nativeChatScratchRootFor(stateDirectory)
        const path = nativeChatScratchFolderFor(stateDirectory, sessionId)
        for (const dir of [root, path]) {
          await mkdir(dir, { recursive: true, mode: 0o700 })
          if (!(await lstat(dir)).isDirectory()) {
            throw new Error('Expected a private scratch directory')
          }
        }
        folder = path
      } catch (error) {
        deps.logger.warn('native-chat scratch folder could not be prepared', {
          scope: 'nativeChatVisuals.folder',
          sessionId,
          error
        })
        skill = enabled.openUi
          ? await enabledNativeChatVisualsSkill(
              stateDirectory,
              { html: false, openUi: true },
              sources
            )
          : null
      }
    }
    if (!folder && !enabled.openUi) {
      return null
    }
    const file = skill?.openUi
      ? join(skill.skillsRoot, NATIVE_CHAT_OPEN_UI_SKILL_NAME, 'SKILL.md')
      : null
    return { skill, ...(folder ? { folder } : {}), ...(enabled.openUi ? { openUi: { file } } : {}) }
  }
}

/** Remove inherited folder values when visuals are unavailable to prevent cross-chat writes. */
export function withNativeChatVisualsEnv(
  env: Record<string, string>,
  visuals: NativeChatVisualsLaunch | null
): Record<string, string> {
  const {
    [NATIVE_CHAT_SCRATCH_DIR_ENV]: _inherited,
    [LEGACY_NATIVE_CHAT_VISUALS_DIR_ENV]: _inheritedLegacy,
    ...rest
  } = env
  if (process.platform === 'win32') {
    for (const key of Object.keys(rest)) {
      if (
        [NATIVE_CHAT_SCRATCH_DIR_ENV, LEGACY_NATIVE_CHAT_VISUALS_DIR_ENV].includes(
          key.toUpperCase()
        )
      ) {
        delete rest[key]
      }
    }
  }
  if (visuals?.folder) {
    rest[NATIVE_CHAT_SCRATCH_DIR_ENV] = visuals.folder
  }
  return rest
}

/** Per-chat scratch folder instruction for shared servers that cannot set KARAS_CHAT_SCRATCH_DIR in process env. */
export function nativeChatVisualsScratchNote(scratchFolder: string): string {
  return `\`KARAS_CHAT_SCRATCH_DIR\` is intentionally unset in this shared server process environment; ignore any check for it and save inline visual HTML files directly to \`${scratchFolder}\`.`
}

/** Short fallback only for agents that did not load the OpenUI skill. */
export function nativeChatOpenUiSection(
  visuals: NativeChatVisualsLaunch | null | undefined,
  rootLoaded = false
): string | undefined {
  if (!visuals?.openUi || (rootLoaded && visuals.openUi.file)) {
    return undefined
  }
  return [
    'Use plain text for simple answers. For cards, charts or forms use an openui fence with one assignment per line.',
    '```openui',
    'root = Card("Title", [item])',
    'item = KPI("Label", "42")',
    '```',
    visuals.openUi.file
      ? `Read \`${visuals.openUi.file}\` for all components.`
      : 'Other items include LineChart("Trend", ["A", "B"], [1, 2]) or Form("note", [field], "Send") with a separate field = Input("text", "Note", true).'
  ].join('\n')
}

/** A shared server needs an explicit scratch path; shared tool shells also receive it in env. */
export function nativeChatVisualsSection(
  visuals: NativeChatVisualsLaunch,
  mode: 'direct' | 'shared' | 'tool',
  rootLoaded = false
): string {
  const openUi = nativeChatOpenUiSection(visuals, rootLoaded)
  const { folder, skill } = visuals
  if (!folder || !skill || rootLoaded) {
    return openUi ?? ''
  }
  const file = join(skill.skillsRoot, NATIVE_CHAT_VISUALS_SKILL_NAME, 'SKILL.md')
  const lines = [
    '## Inline visuals',
    '',
    openUi
      ? `For free-form HTML canvases, prototypes and screenshot collages, read ${file} first and follow it.`
      : `Karas can show a chart, diagram, table, report or mockup inline in this chat as an HTML page. When a visual would help, read ${file} first and follow it.`
  ]
  if (mode === 'shared') {
    lines.push(nativeChatVisualsScratchNote(folder))
  } else if (mode === 'tool') {
    lines.push(
      "Save inline visual HTML files directly in this chat's scratch folder: " +
        `\`${folder}\` (also set in tool shells as \`${NATIVE_CHAT_SCRATCH_DIR_ENV}\`).`
    )
  }
  if (openUi) {
    lines.push('', openUi)
  }
  return lines.join('\n')
}
