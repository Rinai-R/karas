import type { NativeChatTranscriptSlotsInput } from '../../conversation/slots/native-chat-transcript-input'
import type {
  NativeChatMessageSlot,
  NativeChatTranscriptSlot
} from '../../conversation/slots/native-chat-transcript-slot-types'
import { nativeChatMessageSlotHeight } from '../../conversation/slots/native-chat-message-slot-height'
import { nativeChatRowContentMetrics } from '../../viewport/virtualization/native-chat-row-height-estimate'
import {
  drawsNativeChatToolFlowCards,
  type NativeChatToolFlowMode
} from './native-chat-tool-flow-mode'

function isToolFlowSlot(
  slot: NativeChatTranscriptSlot,
  typography: NativeChatTranscriptSlotsInput['typography']
): slot is NativeChatMessageSlot {
  if (slot.kind !== 'message' || !slot.drawsMessage) {
    return false
  }
  if (slot.message.role === 'reasoning') {
    return true
  }
  return nativeChatRowContentMetrics(slot.message, typography).toolCount > 0
}

export function applyNativeChatToolFlowSlots(
  slots: NativeChatTranscriptSlot[],
  toolFlowMode: NativeChatToolFlowMode,
  recentCount: number,
  typography: NativeChatTranscriptSlotsInput['typography']
): NativeChatTranscriptSlot[] {
  if (!drawsNativeChatToolFlowCards(toolFlowMode)) {
    return slots
  }
  // Recent opens the live turn's last N calls, so a long message can open only its last few;
  // once the turn settles nothing stays open, one step looser than running-only.
  let recentLeft = recentCount
  for (let index = slots.length - 1; index >= 0; index -= 1) {
    const slot = slots[index]!
    if (!isToolFlowSlot(slot, typography)) {
      continue
    }
    const metrics = nativeChatRowContentMetrics(slot.message, typography)
    // Expanded also opens result cards whose call another row holds.
    let open =
      slot.message.role === 'reasoning'
        ? 0
        : toolFlowMode === 'expanded'
          ? metrics.toolCount
          : toolFlowMode === 'running'
            ? metrics.runningToolCallCount
            : metrics.toolCallCount
    if (toolFlowMode === 'recent') {
      open = slot.activeTurnIsWorking ? Math.min(open, recentLeft) : 0
      recentLeft -= open
    }
    slot.toolFlowMode = toolFlowMode
    slot.toolFlowOpenCalls = open
    slot.estimatedHeight = nativeChatMessageSlotHeight(slot.message, slot, typography)
  }
  return slots
}
