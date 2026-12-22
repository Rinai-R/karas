import { randomBytes } from 'node:crypto'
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

const restricted = new WeakMap<SessionMcpTools, string>()
const launches = new BoundedMap<
  string,
  { proof: string; spawnToken: string; botId: string; projectId?: string }
>({ maxEntries: 2000 })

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
  const proof = randomBytes(32).toString('hex')
  launches.set(sessionId, { proof, spawnToken, botId: bot.id, projectId: bot.projectId })
  restricted.set(tools, proof)
}

export function privateToolsConfig(tools: SessionMcpTools): string | undefined {
  const proof = restricted.get(tools)
  return proof ? JSON.stringify([proof]) : undefined
}

export function privateLaunchMatches(
  bot: Bot,
  sessionId: string,
  proof: string,
  spawnToken: string
): boolean {
  const launch = launches.get(sessionId)
  return (
    launch?.proof === proof &&
    launch.spawnToken === spawnToken &&
    launch.botId === bot.id &&
    launch.projectId === bot.projectId
  )
}
