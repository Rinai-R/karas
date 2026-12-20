import type {
  NativeChatMessage,
  NativeChatSubagentEntry
} from '../../../../../../shared/native-chat/native-chat-types'
import type { NativeChatTurnStatus } from '../../../../../../shared/native-chat/transcript/turns/native-chat-turn-status'
import type { NativeChatResolvedPrompt } from '../../../../../../shared/native-chat/input/questions/native-chat-resolution-receipt'
import type { NativeChatTurnDiff } from '../../../../../../shared/native-chat/tools/native-chat-turn-diffs'
import type { NativeChatOpenedPullRequest } from '../../../../../../shared/native-chat/tools/native-chat-opened-pull-requests'
import type { BotChatSlotFields } from './native-chat-bot-chat-folds'
import type { NativeChatToolFlowMode } from '../../tools/flow/native-chat-tool-flow-mode'

export type NativeChatTranscriptSlot = NativeChatMessageSlot | NativeChatSubagentHeadSlot

export type NativeChatSubagentHeadSlot = {
  kind: 'subagent'
  agentId: string
  turnKey: string | undefined
  entry: NativeChatSubagentEntry | undefined
  estimatedHeight: number
}

export type NativeChatMessageSlot = {
  kind: 'message'
  message: NativeChatMessage
  turnKey: string | undefined
  activeTurnIsWorking: boolean
  trailingRun: boolean
  receipt: NativeChatResolvedPrompt | undefined
  status: NativeChatTurnStatus | undefined
  statusAbove?: boolean
  completion?: NativeChatTurnStatus
  barJoinsBelow?: boolean
  leaving?: 'row' | 'bar'
  folded: boolean
  drawsMessage: boolean
  turnFolds: boolean
  continuesTurn?: boolean
  endsBlock?: boolean
  inAutomationTurn?: boolean
  inActingTurn?: boolean
  endsResponse?: boolean
  latestResponse?: boolean
  turnDiff: NativeChatTurnDiff | undefined
  openedPullRequests?: readonly NativeChatOpenedPullRequest[]
  estimatedHeight: number
  workRun?: readonly NativeChatMessage[]
  itemNotes?: readonly NativeChatMessage[]
  followsActivity?: boolean
  toolFlowMode?: NativeChatToolFlowMode
  /** In tool flow: how many of the message's calls start open (recent mode: its last ones). */
  toolFlowOpenCalls?: number
} & BotChatSlotFields
