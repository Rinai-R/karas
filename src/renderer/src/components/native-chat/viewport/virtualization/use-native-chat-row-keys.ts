import { useLayoutEffect, useMemo, useRef } from 'react'
import { nativeChatSlotKey } from '../../conversation/slots/native-chat-transcript-slot-selection'
import type { NativeChatTranscriptSlot } from '../../conversation/slots/native-chat-transcript-slots'

/** Only committed row order may anchor the next render, even if React discards a draft. */
export function useNativeChatRowKeys(
  slots: readonly NativeChatTranscriptSlot[]
): readonly string[] {
  const previous = useRef<readonly string[]>([])
  const keys = useMemo(() => {
    const prior = previous.current
    return prior.length === slots.length &&
      slots.every((slot, i) => nativeChatSlotKey(slot) === prior[i])
      ? prior
      : slots.map(nativeChatSlotKey)
  }, [slots])
  useLayoutEffect(() => {
    previous.current = keys
  }, [keys])
  return keys
}
