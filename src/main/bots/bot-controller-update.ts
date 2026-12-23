import type { BotControllerDependencies } from './bot-controller'
import type { BotShareNameChanges } from './bot-share-name-changes'
import {
  type BotEdit,
  requireBotStore,
  requireStoredBot,
  persistBotHomeChange,
  assertShareableHistory
} from './bot-controller-store'
import { assertBotNameFree } from './bot-free-name'
import { applyBotUpdates } from '../../shared/rpc-contract/bots-params'
import { botHomeFolder, writeBotHome } from './bot-home'
import { stampBotLinkOwners } from '../../shared/bot-link-owners'
import { botForManualPicture, knownBotPicture, readBotHomePicture } from './bot-avatar-revision'
function onlyHomeConfig(updates: object): boolean {
  let found = false
  for (const key in updates) {
    if (key !== 'surface' && key !== 'agent' && key !== 'permissionMode' && key !== 'launch') {
      return false
    }
    found = true
  }
  return found
}

export async function saveBotUpdate(
  deps: BotControllerDependencies,
  shareNames: BotShareNameChanges,
  botId: string,
  edit: BotEdit,
  expectedGeneration?: number
) {
  const store = requireBotStore(deps.getStore())
  const current = requireStoredBot(store, botId)
  if (expectedGeneration !== undefined && expectedGeneration !== (current.generation ?? 0)) {
    throw new Error('conflict')
  }
  const home = await readBotHomePicture(deps, current)
  const updates = typeof edit === 'function' ? edit(home.bot) : edit
  if (updates === null) {
    return home.bot
  }
  const pictureChoice = [updates.avatar, updates.avatarColor, updates.avatarOutfit].some(
    (value) => value !== undefined
  )
  const bot =
    updates.avatar !== undefined
      ? botForManualPicture(deps, home, () => store.getFolderWorkspaces())
      : pictureChoice
        ? knownBotPicture(home)
        : home.bot
  if (updates.name !== undefined) {
    assertBotNameFree(store.getBotsIncludingPending?.() ?? store.getBots(), updates.name, botId)
  }
  const updated = applyBotUpdates(bot, updates)
  if (updated.generation === bot.generation && onlyHomeConfig(updates)) {
    return bot
  }
  updated.updatedAt = Date.now()
  assertShareableHistory(updated)
  // Any picture, color or outfit choice counts, even one that sets the same value again. Every other edit
  // keeps the highest revision seen, so rewriting bot.json from a record that lost it can't lower it.
  if (pictureChoice) {
    delete updated.generatedOverMascot
    updated.avatarRevision = (bot.avatarRevision ?? 0) + 1
  }
  const next = stampBotLinkOwners(bot, updated, () => deps.accountUserId?.() ?? null)
  if (home.known || pictureChoice) {
    await writeBotHome(deps.filesystem, botHomeFolder(next, deps.botsRoot()), next)
  }
  if (next.name !== bot.name) {
    store.updateFolderWorkspace(bot.folderWorkspaceId, { name: next.name })
  }
  store.saveBot(next)
  if (next.generation !== bot.generation && (bot.surface === 'tui' || next.surface === 'tui')) {
    await persistBotHomeChange(deps, store, current, home.known ? home.bot : null, next)
  }
  shareNames.saved(bot, next)
  deps.notifyBotsWritten(next.name !== bot.name)
  if (next.agent !== bot.agent) {
    deps.botAgentChanged?.(next)
  }
  return next
}
