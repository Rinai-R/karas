import { chatPaneKeySessionId } from '../../../../src/shared/agent-session/view/chat-pane-address'
import type { TopicMemberRecord } from '../../../../src/shared/topics/topic-schema'
import type { Translate } from '../../i18n/mobile-i18n'
import type { WorkspaceBot, WorkspaceWorker } from './bot-workspace-rows'
import type { HomeBotRow } from './home-bot-rows'

export function topicParticipantNames(
  members: readonly TopicMemberRecord[],
  owner: WorkspaceBot,
  rows: readonly HomeBotRow[],
  workers: readonly WorkspaceWorker[],
  t: Translate
) {
  const names = new Map<string, string>()
  for (const member of members) {
    const { participantId: id, participantKind: kind, hostId } = member
    if (kind === 'human') {
      names.set(id, t('bots.groups.you', 'You'))
      continue
    }
    let name = member.roleLabel?.trim()
    const local = hostId === 'local' || hostId === owner.executionHost
    if (!name && kind === 'bot') {
      name = rows.find(
        (entry) =>
          entry.kind === 'bot' &&
          entry.bot.id === id &&
          (local
            ? entry.placeKey === owner.placeKey
            : entry.pairedHostId === owner.pairedHostId && entry.executionHost === hostId)
      )?.title
    }
    if (!name && kind === 'worker') {
      name = workers.find(({ worker }) => {
        const sameHost =
          !worker.hostId || worker.hostId === 'local' || worker.hostId === owner.executionHost
        if (local ? !sameHost : worker.hostId !== hostId) {
          return false
        }
        if (worker.key === id || worker.dispatchId === id || worker.paneKey === id) {
          return true
        }
        const session = worker.paneKey && chatPaneKeySessionId(worker.paneKey)
        return session && id === `karas_session_id:${session}`
      })?.title
    }
    if (!name) {
      const fallback =
        kind === 'bot'
          ? t('bots.groups.items.filterBot', 'Bot')
          : t('bots.chats.untitledWorker', 'Worker')
      name = `${fallback} ${id.replace(/^(karas_session_id:|term_|bot_)/, '').slice(0, 6)}`
    }
    names.set(id, name)
  }
  return names
}
