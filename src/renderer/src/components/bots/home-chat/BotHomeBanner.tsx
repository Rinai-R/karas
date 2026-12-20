// The chat pill always shows avatar + name (no tooltip needed); header containers at most 260 CSS px wide hide it entirely.
import { useTranslate } from '@/i18n/use-translate'
import { useAppStore } from '@/store'
import type { Bot } from '../../../../../shared/bot-types'
import type { BotOnHost } from '@/lib/bot-hosts'
import { BotAvatar } from '../BotAvatar'
import { useBotHostDown } from '@/lib/bot-host-views'
import './bot-home-banner.css'

/** The chat is on its bot’s page, so this opens that bot’s Activity panel. */
function openBotActivityPanel(): void {
  const { setRightSidebarTab, setRightSidebarOpen } = useAppStore.getState()
  setRightSidebarTab('bot-activity')
  setRightSidebarOpen(true)
}

/** `note`, muted after the name: whose agent it is (a teammate's) or whose Home (the owner on a
 *  teammate's). A shared agent has no Activity panel here, so its pill opens nothing. */
export function BotHomeBanner({
  bot,
  note,
  opensPage = true
}: {
  bot: Pick<Bot, 'id' | 'name' | 'avatar' | 'paused'> & BotOnHost
  note?: string
  opensPage?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const down = useBotHostDown(bot.hostId)
  const status =
    down === 'connecting'
      ? t('bots.row.connecting', 'Connecting…')
      : down
        ? t('bots.row.disconnected', 'Disconnected')
        : bot.paused
          ? t('bots.tabs.homePaused', 'Paused')
          : t('bots.tabs.homeOnline', 'Online')
  const content = (
    <>
      <BotAvatar bot={bot} className="rounded-full text-3xs" />
      <span data-bot-home-banner-name="">{bot.name}</span>
      <span
        data-bot-home-status=""
        className="flex shrink-0 items-center gap-1.5 text-xs font-normal text-muted-foreground"
      >
        <span
          aria-hidden
          className={
            down || bot.paused
              ? 'size-1.5 rounded-full bg-muted-foreground'
              : 'size-1.5 rounded-full bg-status-success'
          }
        />
        {status}
      </span>
      {note ? (
        <span data-bot-home-banner-note="" className="shrink-0 font-normal text-muted-foreground">
          {note}
        </span>
      ) : null}
    </>
  )
  if (!opensPage) {
    return <div data-bot-home-banner="">{content}</div>
  }
  return (
    <button
      type="button"
      data-bot-home-banner=""
      aria-label={t('bots.tabs.homeBanner', "Open {{name}}'s page", { name: bot.name })}
      onClick={(event) => {
        event.stopPropagation()
        openBotActivityPanel()
      }}
    >
      {content}
    </button>
  )
}
