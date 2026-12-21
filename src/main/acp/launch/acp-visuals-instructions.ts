// Agents that cannot load Orca's visuals skill learn of it from their standing instructions.

import { acpCommandName } from '../../../shared/agent-session/requests/acp-command-text'
import type { StructuredAgentSessionAdapter } from '../../native-chat/agent-session-wire/providers/structured-agent-session-adapter'
import type { ReadOnlySessionMode } from '../../bots/bot-look-around-policy'
import type { StructuredAgentSessionLogger } from '../../native-chat/agent-session-wire/host/structured-agent-session-logger'
import {
  LEGACY_NATIVE_CHAT_VISUALS_DIR_ENV,
  NATIVE_CHAT_SCRATCH_DIR_ENV,
  nativeChatOpenUiSection,
  nativeChatVisualsSection,
  withNativeChatVisualsEnv,
  type NativeChatVisualsLaunch
} from '../../native-chat/conversation-files/native-chat-visuals-delivery'
import type { AcpLaunchSpec } from './acp-launch-contract'
import {
  acpLaunchInstructions,
  deliverCursorInstructions,
  type AcpInstructionsLaunch
} from './acp-instructions'

/** HTML needs a skill or instruction channel. OpenUI can also travel with an ordinary prompt. */
export function canLoadAcpVisuals(
  spec: AcpLaunchSpec,
  basis: { readOnly: ReadOnlySessionMode | null; toolFree: boolean }
): boolean {
  return (
    !basis.readOnly &&
    !basis.toolFree &&
    (Boolean(spec.skillRoots) ||
      visualsByInstructions(spec) ||
      spec.sharedToolProcess?.deliverVisuals === true)
  )
}

export type AcpVisualsLaunchFields = AcpInstructionsLaunchFields & {
  /** Per-chat directories granted to the session (such as the inline visuals scratch folder). */
  additionalDirectories?: readonly string[]
  /** This chat's own inline visuals scratch folder, when visuals were prepared for the launch. */
  visualsScratchFolder?: string
  /** Per-chat inline visuals instructions published through a shared tool process plugin. */
  sharedToolVisualsPrompt?: string
  /** Whether the agent already received OpenUI guidance before the first prompt. */
  openUi?: { file: string | null; delivered: boolean }
}

type AcpVisualsInstructions = {
  launch: AcpInstructionsLaunch | null
  visuals: boolean
  openUi: boolean
}

/** Bundles instruction/visual launch fields, per-chat CLI `--add-dir` paths, and visuals env hooks. */
export function acpVisualsLaunch(
  spec: Pick<AcpLaunchSpec, 'sharedServer' | 'sharedToolProcess'>,
  delivered: AcpVisualsInstructions,
  visuals: NativeChatVisualsLaunch | null,
  rootLoaded: boolean
): {
  cliDirs?: readonly string[]
  fields: AcpVisualsLaunchFields
  applyEnv: (env: Record<string, string>) => Record<string, string>
  envToDelete: readonly string[]
} {
  const sharedToolVisualsPrompt =
    spec.sharedToolProcess?.deliverVisuals && visuals
      ? nativeChatVisualsSection(visuals, 'tool', rootLoaded)
      : undefined
  const folder =
    rootLoaded || delivered.visuals || sharedToolVisualsPrompt ? visuals?.folder : undefined
  const dirs = folder ? [folder] : undefined
  const openUi = visuals?.openUi
  const openUiDelivered = Boolean(
    (rootLoaded && openUi?.file) || delivered.openUi || sharedToolVisualsPrompt
  )
  return {
    // Shared servers and shared tool processes serve multiple chats, so per-chat dirs never go on CLI argv.
    ...(!spec.sharedServer && !spec.sharedToolProcess && dirs ? { cliDirs: dirs } : {}),
    fields: {
      ...acpInstructionsLaunchFields(delivered.launch),
      ...(dirs ? { additionalDirectories: dirs, visualsScratchFolder: folder } : {}),
      ...(openUi ? { openUi: { file: openUi.file, delivered: openUiDelivered } } : {}),
      ...(sharedToolVisualsPrompt ? { sharedToolVisualsPrompt } : {})
    },
    applyEnv: (env) => withNativeChatVisualsEnv(env, folder ? visuals : null),
    // An inherited scratch directory belongs to a different chat.
    envToDelete: [
      ...(folder ? [] : [NATIVE_CHAT_SCRATCH_DIR_ENV]),
      LEGACY_NATIVE_CHAT_VISUALS_DIR_ENV
    ]
  }
}

/** Whether the visuals skill may reach this agent through its standing instructions. */
export function visualsByInstructions(spec: AcpLaunchSpec): boolean {
  return spec.instructions !== undefined && !spec.instructionsInWorkspace
}

function optionalAroundSessionOpen(
  agent: AcpLaunchSpec['agent'],
  sessionId: string,
  place: NonNullable<AcpInstructionsLaunch['aroundSessionOpen']>,
  logger?: StructuredAgentSessionLogger
): NonNullable<AcpInstructionsLaunch['aroundSessionOpen']> {
  return async (cwd) => {
    try {
      return await place(cwd)
    } catch (error) {
      logger?.warn(`${agent} cannot place the visuals instructions; the chat has no visuals`, {
        scope: 'nativeChatVisuals.acp',
        sessionId,
        cwd,
        error
      })
      return async () => undefined
    }
  }
}

export type AcpInstructionsLaunchFields = Pick<
  AcpInstructionsLaunch,
  | 'sessionMeta'
  | 'resumeSessionMeta'
  | 'takesSessionMeta'
  | 'sessionMetaOptional'
  | 'aroundSessionOpen'
  | 'release'
>

/** Picks the optional launch fields carried from delivered instructions onto AcpStructuredLaunch. */
export function acpInstructionsLaunchFields(
  instructions: AcpInstructionsLaunch | null
): AcpInstructionsLaunchFields {
  if (!instructions) {
    return {}
  }
  return {
    ...(instructions.sessionMeta
      ? {
          sessionMeta: instructions.sessionMeta,
          takesSessionMeta: instructions.takesSessionMeta,
          ...(instructions.resumeSessionMeta
            ? { resumeSessionMeta: instructions.resumeSessionMeta }
            : {}),
          ...(instructions.sessionMetaOptional ? { sessionMetaOptional: true as const } : {})
        }
      : {}),
    ...(instructions.aroundSessionOpen
      ? { aroundSessionOpen: instructions.aroundSessionOpen }
      : {}),
    ...(instructions.release ? { release: instructions.release } : {})
  }
}

/** Adds the visuals section for an unloaded skill; visuals never stop a chat that would start without them. */
export async function acpInstructionsWithVisuals(
  spec: AcpLaunchSpec,
  deps: { dataDirectory: string; logger?: StructuredAgentSessionLogger },
  input: Parameters<typeof acpLaunchInstructions>[2],
  visuals: NativeChatVisualsLaunch | null,
  rootLoaded = false
): Promise<AcpVisualsInstructions> {
  // Cursor places a temporary workspace rule for HTML. Never put OpenUI in that file.
  const standing: NativeChatVisualsLaunch | null =
    visuals && visualsByInstructions(spec) && !spec.sharedToolProcess?.deliverVisuals
      ? spec.instructions === deliverCursorInstructions
        ? { skill: visuals.skill, folder: visuals.folder }
        : visuals
      : null
  const section =
    standing &&
    nativeChatVisualsSection(standing, spec.sharedServer ? 'shared' : 'direct', rootLoaded)
  if (standing && section) {
    const resumeSessionMeta =
      spec.sharedServer && standing.folder && !rootLoaded
        ? spec.instructions?.resumeVisualsMeta?.(standing.folder)
        : undefined
    try {
      const launch = await acpLaunchInstructions(spec, deps.dataDirectory, {
        ...input,
        visualsOnly: !input.text,
        text: input.text ? `${input.text}\n\n${section}` : section
      })
      const aroundSessionOpen =
        !input.text && launch?.aroundSessionOpen
          ? optionalAroundSessionOpen(
              spec.agent,
              input.sessionId,
              launch.aroundSessionOpen,
              deps.logger
            )
          : undefined
      const withMeta = launch
        ? {
            ...launch,
            ...(!input.text ? { sessionMetaOptional: true as const } : {}),
            ...(aroundSessionOpen ? { aroundSessionOpen } : {}),
            ...(resumeSessionMeta ? { resumeSessionMeta } : {})
          }
        : null
      return { launch: withMeta, visuals: true, openUi: Boolean(standing.openUi) }
    } catch (error) {
      deps.logger?.warn(`${spec.agent} cannot take the visuals instructions`, {
        scope: 'nativeChatVisuals.acp',
        sessionId: input.sessionId,
        error
      })
    }
  }
  return {
    launch: await acpLaunchInstructions(spec, deps.dataDirectory, input),
    visuals: false,
    openUi: false
  }
}

/** Never prefix agent mail or slash commands, even when the composer prepended context. */
export function acpPromptGuidance(
  { takeOpenUiPrompt }: { takeOpenUiPrompt?: () => string | undefined },
  { body, prependedContext }: Parameters<StructuredAgentSessionAdapter['dispatch']>[0]
): (() => string | undefined) | undefined {
  if (!takeOpenUiPrompt || body.from !== undefined) {
    return undefined
  }
  if (!prependedContext && body.blocks.length === 1) {
    return acpCommandName(body) === undefined ? takeOpenUiPrompt : undefined
  }
  const start = prependedContext && 'blocks' in prependedContext ? prependedContext.blocks : 0
  const first = body.blocks[start]
  const offset =
    prependedContext && 'textChars' in prependedContext ? prependedContext.textChars : 0
  return !first || (first.type === 'text' && first.text.slice(offset).trimStart().startsWith('/'))
    ? undefined
    : takeOpenUiPrompt
}

/** Only a prompt actually sent to this session consumes its fallback. */
export function acpOpenUiPrompt(
  launch: Pick<AcpVisualsLaunchFields, 'openUi'> & {
    allowUserOverrides?: boolean
    toolFree?: { cwd: string }
  },
  sessionMetaRefused: boolean,
  sessionId: string,
  enabled?: (sessionId: string) => boolean
): (() => string | undefined) | undefined {
  const { openUi } = launch
  if (
    launch.toolFree ||
    launch.allowUserOverrides === false ||
    (openUi?.delivered && !sessionMetaRefused) ||
    (!enabled && !openUi)
  ) {
    return undefined
  }
  let sent = false
  return () => {
    if (sent || (enabled && !enabled(sessionId))) {
      return undefined
    }
    sent = true
    return nativeChatOpenUiSection({ skill: null, openUi: openUi ?? { file: null } })
  }
}
