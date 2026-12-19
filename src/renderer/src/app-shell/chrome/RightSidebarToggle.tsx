import { memo, Suspense } from 'react'
import { lazyWithRetry } from '@/app-shell/startup/lazy-with-retry'
import { RightSidebar } from '@/components/right-sidebar/right-sidebar-preload'
import { SidebarToggleIcon } from '@/components/icons/SidebarToggleIcon'
import { useTranslate } from '@/i18n/use-translate'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { keepPaneFocusPressProps } from '@/lib/overlay-interaction/focus-keeping-press'
import { useShortcutLabel } from '../../lib/keyboard/useShortcutLabel'
import { useAppStore } from '../../store'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { selectRightSidebarOwnerWorktreeId } from '../../lib/workspace/creation/worktree-creation-surface'
import { useBotForWorkspace } from '../../components/bots/bot-workspace'
import { usePublishedBotNeedsYou } from '../../components/bots/bot-needs-you-published'
import { appStoreActions } from '@/store/actions'

const BotNeedsYouPublisher = lazyWithRetry(() =>
  import('../../components/bots/use-bot-now').then((module) => ({
    default: module.BotNeedsYouPublisher
  }))
)

export const RightSidebarToggle = memo(function RightSidebarToggle(): React.JSX.Element {
  const t = useTranslate()
  const toggleRightSidebar = appStoreActions.toggleRightSidebar
  const rightSidebarShortcutLabel = useShortcutLabel('sidebar.right.toggle')
  const open = useAppStoreKey('rightSidebarOpen')
  const bot = useBotForWorkspace(useAppStore(selectRightSidebarOwnerWorktreeId))
  // A bot page's closed panel badges what needs the owner (the open panel's Activity tab counts it); it never opens by itself.
  const shown = open ? null : bot
  const needsYou = usePublishedBotNeedsYou(shown) ?? 0
  const needsYouLabel =
    needsYou > 0
      ? t('bots.panel.showNeedYou', 'Show panel · {{count}} need you', {
          count: needsYou,
          defaultValue_one: 'Show panel · {{count}} needs you'
        })
      : null
  return (
    <Tooltip>
      {/* Keep the focused trigger mounted while the bot's connector reads load. */}
      {shown ? (
        <Suspense fallback={null}>
          <BotNeedsYouPublisher bot={shown} />
        </Suspense>
      ) : null}
      <TooltipTrigger asChild>
        <button
          className="sidebar-toggle relative mr-2"
          onClick={toggleRightSidebar}
          onPointerEnter={RightSidebar.preload}
          onFocus={RightSidebar.preload}
          {...keepPaneFocusPressProps}
          aria-label={needsYouLabel ?? t('auto.App.9e0b441a91', 'Toggle right sidebar')}
        >
          <SidebarToggleIcon side="right" size={16} />
          {needsYouLabel ? (
            <span
              aria-hidden
              className="absolute -right-0.5 -top-1 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-agent-question px-1 text-3xs font-semibold leading-none text-white tabular-nums ring-2 ring-background"
            >
              {needsYou}
            </span>
          ) : null}
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom" sideOffset={6}>
        {needsYouLabel ??
          t('auto.App.c184e056de', 'Toggle right sidebar ({{value0}})', {
            value0: rightSidebarShortcutLabel
          })}
      </TooltipContent>
    </Tooltip>
  )
})
