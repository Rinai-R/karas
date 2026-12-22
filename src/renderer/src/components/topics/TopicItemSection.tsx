import { useState, type JSX } from 'react'
import { ArrowUpRight, Link2, Plus } from 'lucide-react'
import { Button } from '@/components/ui/button'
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
  const [more, setMore] = useState<'idle' | 'loading' | 'failed'>('idle')
  const failed = state === 'failed' || refreshFailed
  return (
    <Command label="Link existing item" density="menu">
      <CommandInput variant="picker" placeholder="Search by number or title…" />
      <CommandList className="max-h-60">
        {read ? (
          <CommandEmpty>{read.items.length ? 'No matching items' : 'No items yet'}</CommandEmpty>
        ) : null}
        {!read && !failed ? (
          <p role="status" className="p-2 text-xs text-muted-foreground">
            Loading items…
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
          Could not load items
          <Button type="button" size="xs" variant="outline" onClick={retry}>
            Retry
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
            ? 'Retry loading closed items'
            : more === 'loading'
              ? 'Loading…'
              : 'Load more closed items'}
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
  if (!itemUid && !onAction) {
    return null
  }
  const status = BOT_ITEM_STATUSES.find((value) => value === item?.status)
  return (
    <section data-slot="topic-item" className="flex flex-col gap-1.5">
      <div className="flex items-center justify-between gap-2 text-2xs text-muted-foreground">
        <span className="font-semibold tracking-wider uppercase">Item</span>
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
              aria-label={`Open item ${formatBotItemNumber(item.number)}`}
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
              Linked item unavailable
            </span>
          )}
          {onAction ? (
            <Button
              type="button"
              variant="ghost-muted"
              size="xs"
              aria-label="Unlink item"
              disabled={busy}
              onClick={() => onAction({ kind: 'item', action: 'unlink' })}
            >
              Unlink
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
                Link existing item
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
            Create item
          </Button>
        </div>
      ) : null}
    </section>
  )
}
