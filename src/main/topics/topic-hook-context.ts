import { setAgentHookTopicContext } from '../agent-hooks/tool-events/agent-hook-topic-context'
import type { TopicStatusbar } from './topic-statusbar'

type TopicHookRuntime = {
  topicStatusbar: TopicStatusbar
  getTerminalHandleForPaneKey(paneKey: string): string | null
}

/** A terminal agent is a Topic member by its terminal handle; its hooks drive its status notes. */
export function installTopicHookContext(runtime: TopicHookRuntime): void {
  const participantOf = (paneKey: string) => runtime.getTerminalHandleForPaneKey(paneKey)
  setAgentHookTopicContext({
    note: async (paneKey) => {
      const handle = participantOf(paneKey)
      return handle ? runtime.topicStatusbar.note(handle) : null
    },
    personSpoke: (paneKey) => {
      const handle = participantOf(paneKey)
      if (handle) {
        runtime.topicStatusbar.personSpoke(handle)
      }
    },
    compacted: (paneKey) => {
      const handle = participantOf(paneKey)
      if (handle) {
        runtime.topicStatusbar.forgot(handle)
      }
    }
  })
}
