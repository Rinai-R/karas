// A bot session's launch instructions, recorded in its turn context as what its agent was given.
import type { AgentSessionRecord } from '../../shared/agent-session/lifecycle/agent-session-record'
import type { Bot } from '../../shared/bot-types'
import { folderWorkspaceKey } from '../../shared/workspace/identity/workspace-scope'
import { botRulesBlock, botSessionAgent, buildBotPreamble, readBotHomeFiles } from './bot-preamble'
import { type BotHomeFilesystem, localBotHomeFilesystem } from './bot-home'
import type { BotTurnContext } from './bot-turn-context'

function startsFresh(record: BotSessionLaunch): boolean {
  return record.instructionsEachStart || record.providerHandleChain.length === 0
}

/** Karas's Tools and Rules reach the context only when its prompt is built now: a fork may carry on
 *  its source's thread, so only an agent that rebuilds its prompt or switched harness counts it as given. */
function rulesDelivered(record: BotSessionLaunch): boolean {
  return (
    record.instructionsEachStart ||
    (record.providerHandleChain.length === 0 &&
      (!record.forkedFrom || record.providerSwitchedAtFence !== undefined))
  )
}

type BotSessionLaunch = Pick<
  AgentSessionRecord,
  'sessionId' | 'provider' | 'instructionsKey' | 'forkedFrom' | 'providerSwitchedAtFence'
> & {
  location: Pick<AgentSessionRecord['location'], 'workspaceId'>
  /** Empty until the provider has a conversation to resume. */
  providerHandleChain: readonly unknown[]
  /** See `StructuredAgentDefinition.instructionsEachStart`. */
  instructionsEachStart: boolean
}

type PromptBot = Pick<Bot, 'id' | 'name' | 'agent' | 'folderWorkspaceId'> &
  Partial<Pick<Bot, 'skillProjects' | 'shares' | 'shareViewer' | 'members'>>

export async function botLaunchInstructions(
  bot: PromptBot,
  launchDirectory: string,
  linkedSkills: string | null,
  fs: Pick<BotHomeFilesystem, 'readText'> = localBotHomeFilesystem
) {
  const files = await readBotHomeFiles(fs, launchDirectory)
  const preamble = buildBotPreamble({ ...bot, ...files })
  return { files, prompt: linkedSkills ? `${preamble}\n\n${linkedSkills}` : preamble }
}

/** A bot session's preamble, read from the folder it runs in, recorded as what its agent has. */
export async function botSessionInstructions(
  context: Pick<BotTurnContext, 'launched' | 'linkedSkillsLaunched'>,
  bots: readonly PromptBot[],
  record: BotSessionLaunch,
  launchDirectory: string,
  /** How to use its linked projects' skills; a resumed agent gets it on its next turn. */
  linkedSkills: string | null = null,
  fs: Pick<BotHomeFilesystem, 'readText'> = localBotHomeFilesystem
): Promise<string | null> {
  const bot = bots.find(
    (entry) => folderWorkspaceKey(entry.folderWorkspaceId) === record.location.workspaceId
  )
  if (!bot) {
    return null
  }
  const agent = botSessionAgent(bot.agent, record.provider)
  const { files, prompt } = await botLaunchInstructions(
    { ...bot, agent },
    launchDirectory,
    linkedSkills,
    fs
  )
  context.launched(
    record.sessionId,
    bot.id,
    launchDirectory,
    files,
    startsFresh(record),
    {
      block: botRulesBlock(agent, bot),
      name: bot.name,
      delivered: rulesDelivered(record),
      recorded: record.instructionsKey ?? null,
      rebuilt: record.instructionsEachStart
    },
    record.providerHandleChain.length > 0
  )
  const neverLinked = bot.skillProjects === undefined
  context.linkedSkillsLaunched(
    record.sessionId,
    linkedSkills,
    startsFresh(record) || (neverLinked && linkedSkills === null)
  )
  return prompt
}
