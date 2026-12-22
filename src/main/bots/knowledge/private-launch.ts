import { randomBytes } from 'node:crypto'
import { readdir } from 'node:fs/promises'
import { join } from 'node:path'
import { z } from 'zod'
import { lazyZodSchema } from '../../../shared/schema/lazy-zod-schema'
import { readScopedFile } from './scoped-file'
import { digest } from './page'
import type { Bot } from '../../../shared/bot-types'
import type { SessionMcpTools } from '../../mcp-servers/session-mcp-tools'
import { BoundedMap } from '../../../shared/collections/bounded-map'
import { knowledgeBindings } from './bindings'

export function privateHome(
  bot: Pick<
    Bot,
    | 'shares'
    | 'members'
    | 'shareViewer'
    | 'paused'
    | 'slackMirror'
    | 'telegramMirror'
    | 'chatSessionId'
  >,
  sessionId: string
): boolean {
  return (
    !bot.paused &&
    !bot.shareViewer &&
    !bot.shares?.length &&
    bot.members.length === 0 &&
    !bot.slackMirror &&
    !bot.telegramMirror &&
    bot.chatSessionId === sessionId
  )
}

type Candidate = { sessionId: string; spawnToken: string; botId: string; projectId?: string }
const candidates = new WeakMap<SessionMcpTools, Candidate>()
const launches = new BoundedMap<string, Candidate & { proofHash: string }>({ maxEntries: 2000 })

const noServers = lazyZodSchema(() =>
  z.strictObject({
    $schema: z.string().optional(),
    mcpServers: z.strictObject({}).optional()
  })
)
const noExtensions = lazyZodSchema(() =>
  z.object({
    extensions: z.tuple([]).optional(),
    packages: z.tuple([]).optional()
  })
)

function missing(error: unknown): undefined {
  if (error instanceof Error && 'code' in error && error.code === 'ENOENT') {
    return undefined
  }
  throw error
}

async function checkPiDirectory(dir: string): Promise<void> {
  const [mcp, settings, extensions] = await Promise.all([
    readScopedFile(dir, 'mcp.json', 256 * 1024).catch(missing),
    readScopedFile(dir, 'settings.json', 256 * 1024).catch(missing),
    readdir(join(dir, 'extensions')).catch(missing)
  ])
  if (mcp !== undefined) {
    noServers.parse(JSON.parse(mcp))
  }
  if (settings !== undefined) {
    noExtensions.parse(JSON.parse(settings))
  }
  if (extensions?.length) {
    throw new Error('Additional Pi extensions')
  }
}

export async function preparePrivateLaunch(
  bot: Bot,
  sessionId: string,
  tools: SessionMcpTools,
  spawnToken: string
): Promise<void> {
  launches.delete(sessionId)
  if (
    !privateHome(bot, sessionId) ||
    tools.botId !== bot.id ||
    tools.servers.length ||
    bot.hostMcpServers ||
    process.platform === 'win32'
  ) {
    return
  }
  const grants = await knowledgeBindings(bot).catch(() => [])
  if (!grants.length) {
    return
  }
  candidates.set(tools, { sessionId, spawnToken, botId: bot.id, projectId: bot.projectId })
}

/** Only Pi resolution knows both directories the process will load, even with no Host servers. */
export async function privatePiGrant(
  tools: SessionMcpTools,
  agentDir: string,
  cwd: string,
  supportsIsolation: boolean
) {
  const candidate = candidates.get(tools)
  if (!candidate) {
    return undefined
  }
  if (!supportsIsolation) {
    throw new Error('A private Pi launch requires Pi 1.0.4+ without command arguments.')
  }
  try {
    await Promise.all([checkPiDirectory(agentDir), checkPiDirectory(join(cwd, '.pi'))])
  } catch {
    throw new Error(
      'A private Pi launch requires a clean profile and project without MCP servers, packages or extensions.'
    )
  }
  return {
    agentDir,
    launchId: digest(candidate.spawnToken),
    issueProof() {
      if (!candidates.delete(tools)) {
        throw new Error('Already used private Pi launch')
      }
      const proof = randomBytes(32).toString('hex')
      launches.set(candidate.sessionId, { ...candidate, proofHash: digest(proof) })
      return proof
    }
  }
}

export function privateLaunchMatches(
  bot: Bot,
  sessionId: string,
  proof: string,
  spawnToken: string
): boolean {
  const launch = launches.get(sessionId)
  return (
    launch?.proofHash === digest(proof) &&
    launch.spawnToken === spawnToken &&
    launch.botId === bot.id &&
    launch.projectId === bot.projectId
  )
}
