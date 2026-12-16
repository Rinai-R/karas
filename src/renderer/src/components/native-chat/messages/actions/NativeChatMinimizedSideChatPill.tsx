import { MessagesSquare, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { ShortcutKeyCombo } from '@/components/ui/ShortcutKeyCombo'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useTranslate } from '@/i18n/use-translate'
import { useShortcutKeyComboDetails } from '@/lib/keyboard/useShortcutLabel'
import { closeNativeChatSideChat, restoreNativeChatSideChat } from './native-chat-side-chat-actions'
import type { NativeChatSideChatLink } from './native-chat-side-chat-registry'

type NativeChatMinimizedSideChatPillProps = {
  link: NativeChatSideChatLink
  onCloseTab: (tabId: string) => void
}

/** Floating pill shown over the main chat while its side chat is minimized, keeping the session alive. */
export function NativeChatMinimizedSideChatPill({
  link,
  onCloseTab
}: NativeChatMinimizedSideChatPillProps): React.JSX.Element {
  const t = useTranslate()
  const shortcut = useShortcutKeyComboDetails('chat.sideChat')[0]
  const restoreLabel = t('components.native-chat.sideChat.restore', 'Restore side chat')
  const closeLabel = t('components.native-chat.sideChat.close', 'Close side chat')

  return (
    <div
      data-native-chat-side-chat-pill="true"
      className="pointer-events-auto flex items-center gap-1 rounded-full border border-border/80 bg-popover/90 py-1 pr-1 pl-2.5 text-xs text-popover-foreground shadow-md backdrop-blur-md transition-[transform,opacity] duration-[190ms] ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none"
    >
      <button
        type="button"
        aria-label={restoreLabel}
        onClick={() => restoreNativeChatSideChat(link.sourceTabId)}
        className="flex cursor-pointer items-center gap-1.5 rounded-full pr-1 text-left focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
      >
        <span className="relative flex size-3.5 items-center justify-center">
          <MessagesSquare className="size-3.5 text-primary" aria-hidden />
          {link.working ? (
            <span
              aria-hidden
              className="absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-primary animate-pulse motion-reduce:animate-none"
            />
          ) : null}
        </span>
        <span className="font-medium">
          {link.working
            ? t('components.native-chat.sideChat.workingPill', 'Side chat · Replying…')
            : t('components.native-chat.sideChat.bannerTitle', 'Side chat')}
        </span>
        {shortcut ? (
          <span className="ml-0.5 opacity-75">
            <ShortcutKeyCombo size="compact" keys={shortcut.keys} doubleTap={shortcut.doubleTap} />
          </span>
        ) : null}
      </button>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            type="button"
            variant="ghost"
            size="icon-xs"
            aria-label={closeLabel}
            onClick={() => closeNativeChatSideChat(link.sideTabId, onCloseTab)}
          >
            <X className="size-3" />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="top" sideOffset={4}>
          {closeLabel}
        </TooltipContent>
      </Tooltip>
    </div>
  )
}
