import type { Bot } from '../../../shared/bot-types'
import { createNonSecureContextUuid } from '../../../shared/identifiers/non-secure-context-uuid'
import { makePaneKey, parsePaneKey } from '../../../shared/workspace-layout/stable-pane-id'
import { toWebTerminalSurfaceTabId } from '../../../shared/workspace-layout/terminal-surface-id'
import { getRuntimeEnvironmentRegistration } from '@/runtime/rpc/environment-revisions/runtime-environment-revision'
import { useAppStore } from '@/store'
import { subscribeAppStoreKeys } from '@/store/use-app-store-keys'
import {
  SEAM_TAB_MAP_FIELDS,
  SEAM_WORKSPACE_RECORD_FIELDS
} from '@/store/workspace-layout/seam-record-fields'
import { resolveLocalTabIdForHostSessionTab } from '@/runtime/web-session-tabs-sync/identity/tracking-mappings'
import { folderWorkspaceKey } from '../../../shared/workspace/identity/workspace-scope'
import { runtimeTargetEnvironmentId } from '@/runtime/rpc/targets/runtime-client-target'
import { appendNativeChatDraftCache } from '@/components/native-chat/drafts/native-chat-draft-views'
import { requestNativeChatComposerFocus } from '@/components/native-chat/composer/focus/native-chat-composer-focus-intent'
import { activateTabAndFocusPane } from './workspace/tabs/activate-tab-and-focus-pane'
import { activateTerminalTabOnOwner } from './workspace/tabs/terminal-tab-owner-activation'
import {
  isTabOwnedByThisWindow,
  selectInOwnerWindow,
  workspaceRefForRenderer
} from './workspace/ownership/window-ownership-client'
import { readHostBots } from './bot-catalog-snapshot'
import { botTarget, callBotRpc } from './bot-hosts'
import type { BotHomeOpenOptions } from './shared-bot-pending-open'

type TerminalHome = {
  surface: 'tui'
  worktreeId: string
  paneKey: string
  handle: string
  generation: number
}
export type BotHomeTarget =
  | { surface: 'chat'; sessionId: string; generation: number }
  | TerminalHome

export function currentBotHomeTarget(bot: Bot, target: BotHomeTarget): boolean {
  const listed = readHostBots(bot.hostId).find((entry) => entry.id === bot.id)
  const generation = Math.max(bot.generation ?? 0, listed?.generation ?? 0)
  if (!Number.isSafeInteger(target.generation) || target.generation < generation) {
    return false
  }
  if (listed && listed.folderWorkspaceId !== bot.folderWorkspaceId) {
    return false
  }
  if (target.generation === generation) {
    const current = listed && (listed.generation ?? 0) >= (bot.generation ?? 0) ? listed : bot
    if (target.surface !== (current.surface ?? 'chat')) {
      return false
    }
  }
  return target.surface === 'chat'
    ? Boolean(target.sessionId)
    : target.surface === 'tui' &&
        !bot.shareViewer &&
        !listed?.shareViewer &&
        Boolean(target.handle) &&
        target.worktreeId === folderWorkspaceKey(bot.folderWorkspaceId) &&
        typeof target.paneKey === 'string' &&
        parsePaneKey(target.paneKey) !== null
}

export function resolveBotHomeTarget(
  bot: Bot,
  rpc?: BotHomeOpenOptions['rpc']
): Promise<BotHomeTarget> {
  return callBotRpc<BotHomeTarget>(
    bot,
    'bots.home.open',
    {
      botId: bot.id,
      requestId: createNonSecureContextUuid()
    },
    rpc
  )
}

// A background terminal is authoritative on the host before the renderer receives its layout.
function projectedTab(
  target: TerminalHome,
  pane: NonNullable<ReturnType<typeof parsePaneKey>>,
  environmentId: string | null
): string | undefined {
  const tabs = useAppStore.getState().tabsByWorktree[target.worktreeId]
  if (!tabs?.length) {
    return undefined
  }
  if (!environmentId) {
    return tabs.find((tab) => tab.id === pane.tabId)?.id
  }
  const mapped = resolveLocalTabIdForHostSessionTab({
    environmentId,
    worktreeId: target.worktreeId,
    hostTabId: pane.tabId
  })
  if (mapped) {
    return tabs.find((tab) => tab.id === mapped)?.id
  }
  const surfaceId = toWebTerminalSurfaceTabId(`${pane.tabId}::${pane.leafId}`)
  return tabs.find((tab) => tab.id === surfaceId || tab.id === pane.tabId)?.id
}

async function waitForTerminalTab(
  readTab: () => string | undefined,
  wanted: () => boolean
): Promise<string | undefined> {
  const ready = readTab()
  if (ready) {
    return ready
  }
  return new Promise((resolve, reject) => {
    const finish = (tabId?: string): void => {
      unsubscribe()
      clearTimeout(timeout)
      resolve(tabId)
    }
    const unsubscribe = subscribeAppStoreKeys(
      [SEAM_TAB_MAP_FIELDS[0], 'activeWorktreeId', SEAM_WORKSPACE_RECORD_FIELDS[0]],
      () => {
        if (!wanted()) {
          return finish()
        }
        const tabId = readTab()
        if (tabId) {
          finish(tabId)
        }
      }
    )
    const timeout = setTimeout(() => {
      unsubscribe()
      if (wanted()) {
        reject(new Error('bot_home_terminal_not_published'))
      } else {
        resolve(undefined)
      }
    }, 15_000)
  })
}

export async function revealBotTerminal(
  bot: Bot,
  target: TerminalHome,
  openWorkspace: () => boolean,
  stillWanted: () => boolean,
  options?: BotHomeOpenOptions
): Promise<boolean> {
  const pane = parsePaneKey(target.paneKey)
  if (!pane) {
    return false
  }
  const { worktreeId } = target
  const { leafId } = pane
  const environmentId = runtimeTargetEnvironmentId(botTarget(bot))
  const readTab = (): string | undefined => projectedTab(target, pane, environmentId)
  const initialTabId = readTab() ?? pane.tabId
  const registration = environmentId ? getRuntimeEnvironmentRegistration(environmentId) : undefined
  const wanted = (): boolean =>
    stillWanted() &&
    (!environmentId || getRuntimeEnvironmentRegistration(environmentId) === registration) &&
    currentBotHomeTarget(bot, target)
  const saveDraft = (tabId: string): void => {
    if (options?.draft) {
      // Draft storage synchronizes with the owning window without writing to the running process.
      appendNativeChatDraftCache(makePaneKey(tabId, leafId), options.draft, {
        workspaceId: worktreeId,
        executionHostId: bot.hostId
      })
    }
  }
  if (!isTabOwnedByThisWindow(worktreeId, initialTabId, bot.hostId)) {
    const opened = selectInOwnerWindow(
      workspaceRefForRenderer(worktreeId, bot.hostId),
      initialTabId
    )
    if (opened) {
      saveDraft(initialTabId)
    }
    return opened
  }
  if (!useAppStore.getState().getKnownWorktreeById(worktreeId, bot.hostId)) {
    await useAppStore.getState().fetchFolderWorkspaces({ runtimeEnvironmentId: environmentId })
  }
  if (!wanted() || !openWorkspace()) {
    return false
  }
  const tabId = await waitForTerminalTab(readTab, wanted)
  if (!tabId || !wanted() || readTab() !== tabId) {
    return false
  }
  const paneKey = makePaneKey(tabId, leafId)
  activateTabAndFocusPane(tabId, leafId, { flashFocusedPane: true, ackPaneKeyOnSuccess: paneKey })
  activateTerminalTabOnOwner(
    worktreeId,
    tabId,
    leafId,
    environmentId,
    options?.rpc?.expectedEnvironmentPairingRevision ?? registration?.revision
  )
  if (options?.draft) {
    saveDraft(tabId)
    requestNativeChatComposerFocus(tabId, { revealDraft: true })
  }
  return true
}
