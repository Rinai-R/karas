import { useCallback, useEffect, type ReactNode, type RefObject } from 'react'
import { toast } from 'sonner'
import { useAppStore } from '@/store'
import { getShortcutPlatform } from '@/lib/keyboard/shortcut-platform'
import { addAppKeyListener, removeAppKeyListener } from '@/lib/keyboard/app-keyboard-router'
import { keybindingMatchesAction } from '../../../../../../shared/keybindings/matching'
import { NATIVE_CHAT_SUBAGENT_SHEET_ATTRIBUTE } from '../../subagents/native-chat-open-subagent'
import { useTabGroupTabCloseCommands } from '../../../tab-group/workspace-model/useTabGroupTabCloseCommands'
import { formatNativeChatQuote } from '../../../../../../shared/native-chat/input/quotes/native-chat-quote-selection'
import { appendToNativeChatComposerDraft } from '../../drafts/native-chat-composer-draft-store'
import { structuredAgentSessionDraftScopeKey } from '../../drafts/native-chat-draft-scope'
import { NativeChatSideChatBanner } from './NativeChatSideChatBanner'
import { NativeChatMinimizedSideChatPill } from './NativeChatMinimizedSideChatPill'
import {
  minimizeNativeChatSideChat,
  restoreNativeChatSideChat
} from './native-chat-side-chat-actions'
import {
  setNativeChatSideChatWorking,
  useNativeChatSideChatEntry,
  useNativeChatSideChatForSource
} from './native-chat-side-chat-registry'
import type { NativeChatSideChat } from './use-native-chat-side-chat'

export type NativeChatHeaderSideChat = {
  /** 'start' when no side chat exists, 'focus' when open beside, 'restore' when minimized, 'minimize' when inside the side chat itself. */
  action: 'start' | 'focus' | 'restore' | 'minimize'
  opening: boolean
  disabledReason: string | null
  onTrigger: () => void
}

/** Coordinates Cmd+; shortcut, header trigger, banner, and minimized pill for a chat pane. */
export function useNativeChatSideChatDesktop(
  pane: { tabId: string; isVisible: boolean; isFocusedGroup: boolean },
  worktreeId: string | null,
  isWorking: boolean,
  rootRef: RefObject<HTMLDivElement | null>,
  sideChat: NativeChatSideChat | undefined
): {
  headerSideChat: NativeChatHeaderSideChat | undefined
  onQuoteToSideChat: ((text: string) => void) | undefined
  banner: ReactNode
  minimizedPill: ReactNode
} {
  const { tabId, isVisible, isFocusedGroup } = pane
  const sideChatEntry = useNativeChatSideChatEntry(tabId)
  const linkedSideChat = useNativeChatSideChatForSource(tabId)
  const { closeItem: closeSideChatTab } = useTabGroupTabCloseCommands({
    worktreeId: worktreeId ?? ''
  })

  // Mirror live working state onto the registry so the minimized pill shows an active indicator.
  useEffect(() => {
    if (sideChatEntry) {
      setNativeChatSideChatWorking(tabId, isWorking)
    }
  }, [isWorking, sideChatEntry, tabId])

  const trigger = useCallback(() => {
    if (sideChatEntry) {
      minimizeNativeChatSideChat(tabId)
      return
    }
    if (linkedSideChat) {
      restoreNativeChatSideChat(tabId)
      return
    }
    if (!sideChat) {
      return
    }
    void sideChat.open('').then((result) => {
      if ('refused' in result) {
        toast.info(result.refused)
      }
    })
  }, [linkedSideChat, sideChat, sideChatEntry, tabId])

  const openWithQuote = useCallback(
    (selectedText: string) => {
      const quoted = formatNativeChatQuote(selectedText)
      const appendQuote = (sessionId: string): void => {
        appendToNativeChatComposerDraft(
          structuredAgentSessionDraftScopeKey(sessionId),
          { text: quoted },
          undefined,
          () => ({ at: 'end', pending: true })
        )
      }
      if (linkedSideChat) {
        appendQuote(linkedSideChat.sessionId)
        restoreNativeChatSideChat(tabId)
        return
      }
      if (!sideChat) {
        return
      }
      void sideChat.open('', appendQuote).then((result) => {
        if ('refused' in result) {
          toast.info(result.refused)
        }
      })
    },
    [linkedSideChat, sideChat, tabId]
  )

  // Global key listener scoped to this focused/visible chat pane (matching useNativeChatFind).
  const shortcutEnabled = isVisible && (sideChatEntry !== undefined || sideChat !== undefined)
  useEffect(() => {
    if (!shortcutEnabled) {
      return
    }
    const platform = getShortcutPlatform()
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.defaultPrevented || event.repeat) {
        return
      }
      const root = rootRef.current
      const insideRoot =
        root !== null && event.target instanceof Node && root.contains(event.target)
      const insideAnotherChat =
        !insideRoot &&
        event.target instanceof HTMLElement &&
        event.target.closest('[data-native-chat-root="true"]') !== null
      if (!insideRoot && (!isFocusedGroup || insideAnotherChat)) {
        return
      }
      if (
        !keybindingMatchesAction(
          'chat.sideChat',
          event,
          platform,
          useAppStore.getState().keybindings
        )
      ) {
        return
      }
      if (root?.querySelector(`[${NATIVE_CHAT_SUBAGENT_SHEET_ATTRIBUTE}]`)) {
        return
      }
      event.preventDefault()
      event.stopPropagation()
      trigger()
    }
    addAppKeyListener('keydown', onKeyDown)
    return () => removeAppKeyListener('keydown', onKeyDown)
  }, [isFocusedGroup, rootRef, shortcutEnabled, trigger])

  let headerSideChat: NativeChatHeaderSideChat | undefined
  if (sideChatEntry) {
    headerSideChat = {
      action: 'minimize',
      opening: false,
      disabledReason: null,
      onTrigger: trigger
    }
  } else if (linkedSideChat) {
    headerSideChat = {
      action: linkedSideChat.minimized ? 'restore' : 'focus',
      opening: false,
      disabledReason: null,
      onTrigger: trigger
    }
  } else if (sideChat) {
    headerSideChat = {
      action: 'start',
      opening: sideChat.opening,
      disabledReason: sideChat.notReadyReason,
      onTrigger: trigger
    }
  }

  const canQuoteToSideChat =
    !sideChatEntry &&
    (linkedSideChat !== undefined || (sideChat !== undefined && sideChat.notReadyReason === null))

  return {
    headerSideChat,
    onQuoteToSideChat: canQuoteToSideChat ? openWithQuote : undefined,
    banner: sideChatEntry ? (
      <NativeChatSideChatBanner sideTabId={tabId} onCloseTab={closeSideChatTab} />
    ) : null,
    minimizedPill: linkedSideChat?.minimized ? (
      <div className="pointer-events-none flex justify-end px-4 pb-2">
        <NativeChatMinimizedSideChatPill link={linkedSideChat} onCloseTab={closeSideChatTab} />
      </div>
    ) : null
  }
}
