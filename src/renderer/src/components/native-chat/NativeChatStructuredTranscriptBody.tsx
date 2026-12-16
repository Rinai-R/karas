import type { ComponentProps } from 'react'
import { NativeChatRowActionsProvider } from './messages/actions/NativeChatRowActionsProvider'
import { NativeChatOrcaStopContext } from './messages/notices/native-chat-orca-stop-context'
import { NativeChatHostSetupContext } from './host-access/native-chat-host-setup'
import { BotChatSwitchScopeContext } from '../bots/bot-chat-switch'
import {
  NativeChatWorkerApprovalTimeline,
  nativeChatWorkerApprovalParty
} from './worker-approvals/NativeChatWorkerApprovals'
import { NativeChatSubagentTranscripts } from './subagents/NativeChatSubagentTranscripts'
import { NativeChatWorkerChipSlot } from './tools/tasks/dock/worker-chip-slot'
import type { NativeChatStructuredViewProps } from './native-chat-view-types'
import type { NativeChatPaneForks } from './messages/actions/use-native-chat-fork'

type TranscriptProps = Omit<
  ComponentProps<typeof NativeChatSubagentTranscripts>,
  'timedRows' | 'workerChip'
>

/** Wraps the structured transcript in its row-action, stop, setup, switch, and approval providers. */
export function NativeChatStructuredTranscriptBody({
  pane,
  rowChat,
  forks,
  stopView,
  setup,
  switchScope,
  transcriptResetCount,
  transcriptProps
}: {
  pane: Omit<NativeChatStructuredViewProps, 'mode'>
  rowChat: ComponentProps<typeof NativeChatRowActionsProvider>['chat']
  forks: NativeChatPaneForks
  stopView: ComponentProps<typeof NativeChatOrcaStopContext.Provider>['value']
  setup: ComponentProps<typeof NativeChatHostSetupContext.Provider>['value']
  switchScope: ComponentProps<typeof BotChatSwitchScopeContext.Provider>['value']
  transcriptResetCount: number
  transcriptProps: TranscriptProps
}): React.JSX.Element {
  return (
    <NativeChatRowActionsProvider pane={pane} chat={rowChat} forks={forks}>
      <NativeChatOrcaStopContext.Provider value={stopView}>
        <NativeChatHostSetupContext.Provider value={setup}>
          <BotChatSwitchScopeContext.Provider value={switchScope}>
            <NativeChatWorkerApprovalTimeline
              party={nativeChatWorkerApprovalParty(pane)}
              target={pane.target}
            >
              {(timedRows) => (
                <NativeChatSubagentTranscripts
                  // A rewind or a /clear replaces the conversation; switching chats reuses the list.
                  key={transcriptResetCount}
                  {...transcriptProps}
                  timedRows={timedRows}
                  workerChip={<NativeChatWorkerChipSlot />}
                />
              )}
            </NativeChatWorkerApprovalTimeline>
          </BotChatSwitchScopeContext.Provider>
        </NativeChatHostSetupContext.Provider>
      </NativeChatOrcaStopContext.Provider>
    </NativeChatRowActionsProvider>
  )
}
