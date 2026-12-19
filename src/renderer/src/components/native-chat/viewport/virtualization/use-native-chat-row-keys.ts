import { useMemo } from 'react'
import { useShallow } from '@/store/shallow'
import { nativeChatSlotKey } from '../../conversation/slots/native-chat-transcript-slot-selection'
import type { NativeChatTranscriptSlot } from '../../conversation/slots/native-chat-transcript-slots'

function selectRowKeys(slots: readonly NativeChatTranscriptSlot[]): readonly string[] {
  return slots.map(nativeChatSlotKey)
}

/** Skip projection on scroll and preserve measured offsets across content-only revisions. */
export function useNativeChatRowKeys(
  slots: readonly NativeChatTranscriptSlot[]
): readonly string[] {
  const selectKeys = useShallow(selectRowKeys)
  return useMemo(() => selectKeys(slots), [selectKeys, slots])
}
