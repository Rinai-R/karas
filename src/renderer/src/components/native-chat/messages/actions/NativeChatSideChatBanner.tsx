import { Fragment } from 'react'
import { MessagesSquare, Minus, Pin, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { ShortcutKeyCombo } from '@/components/ui/ShortcutKeyCombo'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useTranslate } from '@/i18n/use-translate'
import { useShortcutKeyComboDetails } from '@/lib/keyboard/useShortcutLabel'
import {
  closeNativeChatSideChat,
  minimizeNativeChatSideChat
} from './native-chat-side-chat-actions'
import { promoteNativeChatSideChat } from './native-chat-side-chat-registry'

type NativeChatSideChatBannerProps = {
  sideTabId: string
  onCloseTab: (tabId: string) => void
}

/** Compact top strip marking an ephemeral side chat with Claude-Desktop-style minimize, keep, and close controls. */
export function NativeChatSideChatBanner({
  sideTabId,
  onCloseTab
}: NativeChatSideChatBannerProps): React.JSX.Element {
  const t = useTranslate()
  const shortcutCombos = useShortcutKeyComboDetails('chat.sideChat')
  const minimizeLabel = t('components.native-chat.sideChat.minimize', 'Minimize side chat')
  const keepLabel = t('components.native-chat.sideChat.keepAsTab', 'Keep as regular tab')
  const closeLabel = t('components.native-chat.sideChat.close', 'Close side chat')

  return (
    <div
      data-native-chat-side-chat-banner="true"
      className="flex shrink-0 items-center justify-between gap-2 border-b border-border/60 bg-muted/35 px-3 py-1 text-xs text-muted-foreground"
    >
      <div className="flex min-w-0 items-center gap-1.5">
        <MessagesSquare className="size-3.5 shrink-0 text-primary" aria-hidden />
        <span className="font-medium text-foreground">
          {t('components.native-chat.sideChat.bannerTitle', 'Side chat')}
        </span>
        <span aria-hidden className="text-border">
          ·
        </span>
        <span className="truncate text-muted-foreground">
          {t('components.native-chat.sideChat.bannerHint', 'Replies stay out of the main thread')}
        </span>
      </div>
      <div className="flex shrink-0 items-center gap-0.5">
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={minimizeLabel}
              onClick={() => minimizeNativeChatSideChat(sideTabId)}
            >
              <Minus className="size-3" />
            </Button>
          </TooltipTrigger>
          <TooltipContent side="bottom" sideOffset={4}>
            <span className="inline-flex items-center gap-1.5">
              <span>
                {minimizeLabel}
                {shortcutCombos.length > 0 ? ': ' : null}
              </span>
              {shortcutCombos.map((shortcut, index) => (
                <Fragment key={JSON.stringify([shortcut.keys, shortcut.doubleTap])}>
                  {index > 0 ? <span>{', '}</span> : null}
                  <ShortcutKeyCombo
                    size="compact"
                    onFill
                    keys={shortcut.keys}
                    doubleTap={shortcut.doubleTap}
                  />
                </Fragment>
              ))}
            </span>
          </TooltipContent>
        </Tooltip>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={keepLabel}
              onClick={() => promoteNativeChatSideChat(sideTabId)}
            >
              <Pin className="size-3" />
            </Button>
          </TooltipTrigger>
          <TooltipContent side="bottom" sideOffset={4}>
            {keepLabel}
          </TooltipContent>
        </Tooltip>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={closeLabel}
              onClick={() => closeNativeChatSideChat(sideTabId, onCloseTab)}
            >
              <X className="size-3" />
            </Button>
          </TooltipTrigger>
          <TooltipContent side="bottom" sideOffset={4}>
            {closeLabel}
          </TooltipContent>
        </Tooltip>
      </div>
    </div>
  )
}
