import type { RefObject } from 'react'
import type { TextInputInstance } from 'react-native'
import type {
  MobileNativeChatPickerPresentation,
  MobileNativeChatSessionOptionPickersProps
} from '../../input/session-options/MobileNativeChatSessionOptionPickers'
import { useMobileNativeChatPickerPresentation } from '../../input/session-options/use-mobile-native-chat-picker-presentation'
import { useMobileComposerFocus } from '../drafts/mobile-native-chat-draft-inputs'

export type MobileNativeChatComposerLayout = {
  fieldFocusProps: { onFocus: () => void; onBlur: () => void }
  collapsed: boolean
  showOptions: boolean
  picker: {
    presentation: MobileNativeChatPickerPresentation | null
    onNavigate: (page: string | null) => void
    onDrawerOpen: (page: string) => void
    onDrawerAfterClose: () => void
  }
}

export function useMobileNativeChatComposerLayout({
  draftScopeKey,
  fieldRef,
  sessionOptions,
  idle,
  hasChips,
  hasRoomReplies = false
}: {
  draftScopeKey?: string | null
  fieldRef: RefObject<TextInputInstance | null>
  sessionOptions?: MobileNativeChatSessionOptionPickersProps | null
  idle: boolean
  hasChips: boolean
  hasRoomReplies?: boolean
}): MobileNativeChatComposerLayout {
  const { focused, fieldFocusProps } = useMobileComposerFocus(draftScopeKey)
  const [presentation, setPicker] = useMobileNativeChatPickerPresentation(
    sessionOptions?.controller.optionPickerRequest
  )
  // Only group chats need the extra row on focus, to choose who replies.
  const collapsed = idle && !hasChips && !(focused && hasRoomReplies)
  const switchable = !!sessionOptions?.harnessSwitch?.activeAgent
  const snapshot = sessionOptions?.controller.snapshot
  const showOptions = switchable || !!snapshot?.some((entry) => entry.id !== 'interactionMode')
  return {
    fieldFocusProps,
    collapsed,
    showOptions,
    picker: {
      presentation,
      // A pick that lands after Done must not reopen the closing sheet.
      onNavigate: (page) => {
        // An unavailable page never mounted a drawer to finish closing.
        if (
          page === null &&
          !switchable &&
          !snapshot?.some((entry) => entry.id !== 'interactionMode' && entry.settable)
        ) {
          setPicker(null)
          return
        }
        setPicker((current) => (current?.page == null ? current : { ...current, page }))
      },
      onDrawerOpen: (page: string) => setPicker({ page, refocus: focused }),
      onDrawerAfterClose: () => {
        if (presentation?.refocus) {
          fieldRef.current?.focus()
        }
        setPicker(null)
      }
    }
  }
}
