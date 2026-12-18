import type { BotChatTreeChat, BotChatTreeWorker } from '../../../../src/shared/bots/bot-chat-tree'
import { botGroupSessionIds } from '../../../../src/shared/bots/bot-group'
import {
  LOCAL_EXECUTION_HOST_ID,
  toRuntimeExecutionHostId
} from '../../../../src/shared/execution-host/execution-host'
import { hostBotsKey } from '../../bots/host-bots-read'
import { chatSessionId } from '../../bots/items/use-phone-chat-prompts'
import { workerStatus, type WorkerStatus } from '../../bots/MobileBotWorkspaceWorker'
import type { Translate } from '../../i18n/mobile-i18n'
import { agentRowTimeAt } from '../../worktree/agent-lineage/agent-row-display'
import type { HostWorktreeInfo } from '../../worktree/catalog/home-worktree-info'
import type { HomeBotRow } from './home-bot-rows'

export type WorkspaceBot = Extract<HomeBotRow, { kind: 'bot' }>
export type WorkspaceTopic = Extract<HomeBotRow, { kind: 'group' }>
export type WorkspaceWorker = {
  worker: BotChatTreeWorker
  coordinator: string
  status: WorkerStatus
  title: string
  detail: string
  at: number
  topic?: WorkspaceTopic
}

export function workspaceTopics(rows: readonly HomeBotRow[], row: WorkspaceBot) {
  return rows
    .filter((entry): entry is WorkspaceTopic => {
      if (entry.kind !== 'group') {
        return false
      }
      if (entry.placeKey === row.placeKey) {
        return entry.group.members.some((member) => member.botId === row.bot.id)
      }
      // A remote member is addressed by its home chat, not by a bot id shared across computers.
      return (
        entry.group.remoteMembers?.some(
          (member) =>
            member.botId === row.bot.id &&
            member.chatSessionId === row.bot.chatSessionId &&
            (entry.pairedHostId !== row.pairedHostId ||
              toRuntimeExecutionHostId(member.environmentId) === row.executionHost)
        ) ?? false
      )
    })
    .sort((a, b) => (b.activityAt || b.group.createdAt) - (a.activityAt || a.group.createdAt))
}

/** Group sessions, including threads and past members, keep their original topic. */
export function workspaceWorkers(
  row: WorkspaceBot,
  topics: readonly WorkspaceTopic[],
  chats: readonly BotChatTreeChat[],
  host: HostWorktreeInfo | undefined,
  labels: ReadonlyMap<string, string>,
  t: Translate
) {
  const bySession = new Map<string, WorkspaceTopic>()
  for (const topic of topics) {
    if (topic.placeKey === row.placeKey) {
      for (const id of botGroupSessionIds([topic.group, ...(topic.group.threads ?? [])])) {
        bySession.set(id, topic)
      }
    }
  }
  const observed = new Map<string, number>()
  for (const entry of host?.agents ?? []) {
    const execution = entry.executionHost?.id ?? LOCAL_EXECUTION_HOST_ID
    observed.set(
      `${execution}\n${entry.worktreeId}\n${entry.agent.paneKey}`,
      agentRowTimeAt(entry.agent)
    )
  }
  const rows: WorkspaceWorker[] = []
  const pages: { chatId: string; topic?: WorkspaceTopic; remaining: number; cursor: number }[] = []
  const running = new Set(chats.flatMap((chat) => chat.running.map((worker) => worker.key)))
  const seen = new Set<string>()
  for (const chat of chats) {
    const coordinator = chatSessionId(chat)
    const topic = bySession.get(chat.chatId) ?? bySession.get(coordinator)
    const source =
      topic?.title ?? (chat.origin === 'home' ? t('bots.chats.home', 'Home Chat') : chat.title)
    const append = (worker: BotChatTreeWorker, finished: boolean) => {
      // A paged result can still include a worker that a newer read shows running again.
      if (seen.has(worker.key) || (finished && running.has(worker.key))) {
        return
      }
      seen.add(worker.key)
      const execution =
        worker.hostId && worker.hostId !== LOCAL_EXECUTION_HOST_ID
          ? worker.hostId
          : row.executionHost
      const computer =
        execution === row.executionHost
          ? row.hostLabel
          : labels.get(hostBotsKey(row.pairedHostId, execution))
      const title = worker.title || t('bots.chats.untitledWorker', 'Worker')
      const detail = [worker.agent || worker.branch, computer, source].filter(Boolean).join(' · ')
      const liveAt =
        !finished && worker.worktreeId && worker.paneKey
          ? observed.get(`${execution}\n${worker.worktreeId}\n${worker.paneKey}`)
          : undefined
      const at = Math.max(worker.startedAt, worker.settledAt ?? 0, liveAt ?? 0)
      rows.push({ worker, coordinator, title, detail, status: workerStatus(worker), at, topic })
    }
    for (const worker of chat.running) {
      append(worker, false)
    }
    for (const worker of chat.finished) {
      append(worker, true)
    }
    const remaining = chat.finishedTotal - chat.finished.length
    if (remaining > 0) {
      const last = chat.finished.at(-1)
      pages.push({
        chatId: chat.chatId,
        topic,
        remaining,
        cursor: last?.settledAt ?? last?.startedAt ?? 0
      })
    }
  }
  rows.sort((a, b) => b.at - a.at || a.worker.key.localeCompare(b.worker.key))
  pages.sort((a, b) => b.cursor - a.cursor)
  return { rows, pages }
}
