import type { NativeChatMessage } from '../../../../../../shared/native-chat/native-chat-types'
import {
  nativeChatTurnFoldRow,
  type NativeChatTurnFoldRow
} from '../../../../../../shared/native-chat/transcript/folding/native-chat-turn-fold'
import type { NativeChatTranscriptSlotsInput } from './native-chat-transcript-input'

export function hidesNativeChatReasoningRow(
  input: Pick<NativeChatTranscriptSlotsInput, 'hidesReasoning'>,
  message: Pick<NativeChatMessage, 'role'>
): boolean {
  return input.hidesReasoning === true && message.role === 'reasoning'
}

/** The rows as the turn fold reads them; hidden reasoning draws nothing, so it never makes a turn foldable. */
export function nativeChatTranscriptFoldRows(
  input: Pick<
    NativeChatTranscriptSlotsInput,
    'turnKeys' | 'receipts' | 'botAnswers' | 'hidesReasoning'
  >,
  messages: readonly NativeChatMessage[]
): NativeChatTurnFoldRow[] {
  return messages.map((message, index) => {
    const row = nativeChatTurnFoldRow(
      message,
      input.turnKeys[index],
      input.receipts.get(message.id),
      input.botAnswers
    )
    return hidesNativeChatReasoningRow(input, message) ? { ...row, draws: false } : row
  })
}
