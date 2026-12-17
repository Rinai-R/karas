import type { NativeChatTranscriptSlotsInput } from '../../conversation/slots/native-chat-transcript-input'
import type {
  NativeChatMessageSlot,
  NativeChatTranscriptSlot
} from '../../conversation/slots/native-chat-transcript-slot-types'
import { nativeChatMessageSlotHeight } from '../../conversation/slots/native-chat-message-slot-height'
import { nativeChatRowContentMetrics } from '../../viewport/virtualization/native-chat-row-height-estimate'
import {
  isExpandedToolFlowMode,
  RECENT_EXPANDED_TOOL_SLOTS,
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
  typography: NativeChatTranscriptSlotsInput['typography']
): NativeChatTranscriptSlot[] {
  if (!isExpandedToolFlowMode(toolFlowMode)) {
    return slots
  }
  const toolSlotIndexes: number[] = []
  for (const [index, slot] of slots.entries()) {
    if (isToolFlowSlot(slot, typography)) {
      toolSlotIndexes.push(index)
    }
  }
  if (toolSlotIndexes.length === 0) {
    return slots
  }
  const openStart =
    toolFlowMode === 'recent' ? Math.max(0, toolSlotIndexes.length - RECENT_EXPANDED_TOOL_SLOTS) : 0
  const openIndexes = new Set(toolSlotIndexes.slice(openStart))
  for (const index of toolSlotIndexes) {
    const slot = slots[index]
    if (slot?.kind !== 'message') {
      continue
    }
    const toolFlowDefaultOpen = slot.message.role === 'reasoning' || openIndexes.has(index)
    slot.toolFlowMode = toolFlowMode
    slot.toolFlowDefaultOpen = toolFlowDefaultOpen
    slot.estimatedHeight = nativeChatMessageSlotHeight(slot.message, slot, typography)
  }
  return slots
}
