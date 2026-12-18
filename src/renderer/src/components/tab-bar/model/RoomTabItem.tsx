import type { ComponentProps } from 'react'
import { Hash } from 'lucide-react'
import { toast } from 'sonner'
import SortableTab from '../terminal-tabs/SortableTab'
import { BotGroupTabIcon } from '../../bots/BotGroupTabIcon'
import { renameBotGroupRoom } from '@/lib/bot-group-room-rename'
import { botGroupRenameErrorMessage } from '../../bots/bot-presentation'
import type { Bot } from '../../../../../shared/bot-types'
import type { TabBarItem } from './tab-bar-item-model'

type RoomItem = Extract<TabBarItem, { type: 'room' }>
type SortableTabBaseProps = Omit<
  ComponentProps<typeof SortableTab>,
  | 'tab'
  | 'agent'
  | 'isExpanded'
  | 'onActivate'
  | 'onToggleExpand'
  | 'canSplitTerminal'
  | 'onSetCustomTitle'
  | 'identityIcon'
  | 'identityDetail'
  | 'unread'
>

/** Renders a room tab: either a Topic (`topic:…`) with `#` icon or a BotGroup room with member faces. */
export function RoomTabItem({
  item,
  worktreeId,
  sortableTabProps,
  onActivate,
  roomMembers,
  roomUnread
}: {
  item: RoomItem
  worktreeId: string
  sortableTabProps: SortableTabBaseProps
  onActivate: (tabId: string) => void
  roomMembers: readonly Bot[]
  roomUnread: boolean
}): React.JSX.Element {
  const isTopic = item.data.entityId.startsWith('topic:')
  return (
    <SortableTab
      {...sortableTabProps}
      tab={{
        id: item.id,
        worktreeId,
        title: item.data.label,
        customTitle: item.data.customLabel,
        color: item.data.color
      }}
      agent={null}
      isExpanded={false}
      onActivate={onActivate}
      onToggleExpand={() => {}}
      canSplitTerminal={false}
      onSetCustomTitle={(_tabId, name) => {
        if (isTopic) {
          return
        }
        renameBotGroupRoom(
          item.data.entityId,
          name,
          item.data.customLabel ?? item.data.label
        ).catch((error: unknown) => toast.error(botGroupRenameErrorMessage(error)))
      }}
      identityIcon={
        isTopic ? (
          <Hash className="size-3.5 text-muted-foreground" aria-hidden="true" />
        ) : (
          <BotGroupTabIcon members={roomMembers} />
        )
      }
      identityDetail={
        !isTopic && roomMembers.length > 0 ? roomMembers.map((m) => m.name).join(', ') : undefined
      }
      unread={roomUnread}
    />
  )
}
