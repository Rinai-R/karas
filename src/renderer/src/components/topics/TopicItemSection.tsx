import { useState, type JSX } from 'react'
import { ArrowUpRight, Link2, Plus } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { useTranslate } from '@/i18n/use-translate'
import { NativeChatPendingIcon } from '@/components/native-chat/queue/NativeChatPendingIcon'
import {
  Command,
  CommandEmpty,
  CommandInput,
  CommandItem,
  CommandList
} from '@/components/ui/command'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { readMoreBotItems, useBotItems } from '@/components/bots/items/use-bot-items'
import { useBotItemStatusName } from '@/components/bots/items/bot-item-status-name'
import { BOT_ITEM_STATUSES, formatBotItemNumber } from '../../../../shared/bots/bot-items'
import type { Bot } from '../../../../shared/bot-types'
import type { TopicLinkedItem } from '../../../../shared/topics/topic-schema'
import type { TopicOverviewAction } from './topic-pane-data'

type TopicItemSectionProps = {
  owner?: Bot
  itemUid?: string
  item?: TopicLinkedItem
  onAction?: (action: TopicOverviewAction) => void
  onOpenItem?: (uid: string) => void
  busy: boolean
  pending?: 'create' | 'link' | 'unlink'
}

function ItemPicker({
  owner,
  onSelect
}: {
  owner: Bot
  onSelect: (uid: string) => void
}): JSX.Element {
  const { read, state, refreshFailed, retry } = useBotItems(owner)
  const statusName = useBotItemStatusName()
  const t = useTranslate()
  const [more, setMore] = useState<'idle' | 'loading' | 'failed'>('idle')
  const failed = state === 'failed' || refreshFailed
  return (
    <Command label={t('topics.item.link', 'Link existing item')} density="menu">
      <CommandInput
        variant="picker"
        placeholder={t('topics.item.search', 'Search by number or title…')}
      />
      <CommandList className="max-h-60">
        {read ? (
          <CommandEmpty>
            {read.items.length
              ? t('bots.items.empty.filtered', 'No items match.')
              : t('bots.items.empty.title', 'No items yet')}
          </CommandEmpty>
        ) : null}
        {!read && !failed ? (
          <p role="status" className="p-2 text-xs text-muted-foreground">
            {t('bots.items.loading', 'Loading items…')}
          </p>
        ) : null}
        {read?.items.map((row) => (
          <CommandItem
            key={row.uid}
            value={row.uid}
            keywords={[formatBotItemNumber(row.number), row.title]}
            selection="palette"
            onSelect={() => onSelect(row.uid)}
          >
            <span className="shrink-0 text-muted-foreground tabular-nums">
              {formatBotItemNumber(row.number)}
            </span>
            <span className="min-w-0 flex-1 truncate" title={row.title}>
              {row.title}
            </span>
            <span className="shrink-0 text-2xs text-muted-foreground">
              {statusName(row.status)}
            </span>
          </CommandItem>
        ))}
      </CommandList>
      {failed ? (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 border-t border-border p-2 text-xs"
        >
          {t('bots.items.readFailed', "Couldn't read items.")}
          <Button type="button" size="xs" variant="outline" onClick={retry}>
            {t('common.retry', 'Retry')}
          </Button>
        </div>
      ) : read?.nextClosedCursor ? (
        <Button
          type="button"
          size="xs"
          variant="ghost-inset"
          disabled={more === 'loading'}
          onClick={() => {
            setMore('loading')
            void readMoreBotItems(owner).then((result) => setMore(result ? 'idle' : 'failed'))
          }}
        >
          {more === 'failed'
            ? t('topics.item.retryClosed', 'Retry loading closed items')
            : more === 'loading'
              ? t('bots.items.loading', 'Loading items…')
              : t('topics.item.moreClosed', 'Load more closed items')}
        </Button>
      ) : null}
    </Command>
  )
}

export function TopicItemSection({
  owner,
  itemUid,
  item,
  onAction,
  onOpenItem,
  busy,
  pending
}: TopicItemSectionProps): JSX.Element | null {
  const [open, setOpen] = useState(false)
  const statusName = useBotItemStatusName()
  const t = useTranslate()
  if (!itemUid && !onAction) {
    return null
  }
  const status = BOT_ITEM_STATUSES.find((value) => value === item?.status)
  return (
    <section data-slot="topic-item" className="flex flex-col gap-1.5">
      <div className="flex items-center justify-between gap-2 text-2xs text-muted-foreground">
        <span className="font-semibold tracking-wider uppercase">
          {t('topics.item.title', 'Item')}
        </span>
        {item ? (
          <span data-status={item.status}>{status ? statusName(status) : item.status}</span>
        ) : null}
      </div>
      {itemUid ? (
        <div className="flex min-w-0 items-center gap-1">
          {item ? (
            <Button
              type="button"
              variant="ghost-inset"
              size="xs"
              className="min-w-0 flex-1 justify-start"
              aria-label={t('topics.item.open', 'Open item {{number}}', {
                number: formatBotItemNumber(item.number)
              })}
              disabled={!onOpenItem}
              onClick={() => onOpenItem?.(item.uid)}
            >
              <span className="shrink-0 text-muted-foreground tabular-nums">
                {formatBotItemNumber(item.number)}
              </span>
              <span className="truncate" title={item.title}>
                {item.title}
              </span>
              <NativeChatPendingIcon pending={pending === 'unlink'} className="size-3.5">
                <ArrowUpRight className="size-3.5" aria-hidden="true" />
              </NativeChatPendingIcon>
            </Button>
          ) : (
            <span className="min-w-0 flex-1 truncate text-muted-foreground" title={itemUid}>
              {t('topics.item.unavailable', 'Linked item unavailable')}
            </span>
          )}
          {onAction ? (
            <Button
              type="button"
              variant="ghost-muted"
              size="xs"
              aria-label={t('topics.item.unlinkLabel', 'Unlink item')}
              disabled={busy}
              onClick={() => onAction({ kind: 'item', action: 'unlink' })}
            >
              {t('topics.item.unlink', 'Unlink')}
            </Button>
          ) : null}
        </div>
      ) : onAction ? (
        <div className="flex flex-wrap gap-1.5">
          <Popover open={open && !busy} onOpenChange={setOpen}>
            <PopoverTrigger asChild>
              <Button type="button" size="xs" variant="outline" disabled={busy || !owner}>
                <NativeChatPendingIcon pending={pending === 'link'} className="size-3.5">
                  <Link2 className="size-3.5" aria-hidden="true" />
                </NativeChatPendingIcon>
                {t('topics.item.link', 'Link existing item')}
              </Button>
            </PopoverTrigger>
            <PopoverContent tone="panel" align="start" className="w-80" wheelScroll>
              {owner ? (
                <ItemPicker
                  owner={owner}
                  onSelect={(itemUid) => {
                    setOpen(false)
                    onAction({ kind: 'item', action: 'link', itemUid })
                  }}
                />
              ) : null}
            </PopoverContent>
          </Popover>
          <Button
            type="button"
            size="xs"
            variant="ghost-inset"
            disabled={busy}
            onClick={() => onAction({ kind: 'item', action: 'create' })}
          >
            <NativeChatPendingIcon pending={pending === 'create'} className="size-3.5">
              <Plus className="size-3.5" aria-hidden="true" />
            </NativeChatPendingIcon>
            {t('topics.item.create', 'Create item')}
          </Button>
        </div>
      ) : null}
    </section>
  )
}
