import {
  isToolCallBlock,
  type NativeChatBlock
} from '../../../../../../shared/native-chat/native-chat-types'
import type { NativeChatToolFlowMode } from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'

export type { NativeChatToolFlowMode }

export function nextNativeChatToolFlowMode(mode: NativeChatToolFlowMode): NativeChatToolFlowMode {
  switch (mode) {
    case 'expanded':
      return 'running'
    case 'running':
      return 'recent'
    case 'recent':
      return 'compact'
    case 'compact':
      return 'expanded'
  }
}

/** Every mode but compact draws each tool call as its own card; compact keeps collapsed run headers. */
export function drawsNativeChatToolFlowCards(mode: NativeChatToolFlowMode | undefined): boolean {
  return mode !== undefined && mode !== 'compact'
}

/** Whether a card starts open. `ordinal` counts the calls before its block in the message; recent
 *  mode opens the message's last `openCalls` of `callCount` calls. */
export function nativeChatToolFlowCardOpen(
  mode: NativeChatToolFlowMode | undefined,
  block: NativeChatBlock,
  placement: { ordinal: number; callCount: number; openCalls: number }
): boolean {
  switch (mode) {
    case 'expanded':
      return true
    case 'running':
      return isToolCallBlock(block) && block.state === 'running'
    case 'recent':
      return (
        isToolCallBlock(block) && placement.ordinal >= placement.callCount - placement.openCalls
      )
    case 'compact':
    case undefined:
      return false
  }
}
