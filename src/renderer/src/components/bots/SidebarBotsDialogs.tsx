import type { Bot } from '../../../../shared/bots/bot-record-schemas'
import type { BotGroup } from '../../../../shared/bots/bot-group-record-schema'
import {
  LazyBotGroupMembersDialog,
  LazyImportBotDialog,
  LazyNewBotDialog
} from './lazy-bot-dialogs'

type SidebarBotsDialogsProps = {
  newBotOpen: boolean
  onNewBotOpenChange: (open: boolean) => void
  importOpen: boolean
  onImportOpenChange: (open: boolean) => void
  editingGroup: BotGroup | 'new' | null
  onCloseEditingGroup: () => void
  onOpenBot: () => void
  windowScoped: boolean
  bots: readonly Bot[]
}

export function SidebarBotsDialogs({
  newBotOpen,
  onNewBotOpenChange,
  importOpen,
  onImportOpenChange,
  editingGroup,
  onCloseEditingGroup,
  onOpenBot,
  windowScoped,
  bots
}: SidebarBotsDialogsProps): React.JSX.Element {
  return (
    <>
      {newBotOpen ? (
        <LazyNewBotDialog
          open={newBotOpen}
          onOpenChange={onNewBotOpenChange}
          onCreated={onOpenBot}
          onImport={() => onImportOpenChange(true)}
        />
      ) : null}
      {importOpen ? (
        <LazyImportBotDialog
          open={importOpen}
          onOpenChange={onImportOpenChange}
          onCreated={onOpenBot}
        />
      ) : null}
      {editingGroup ? (
        <LazyBotGroupMembersDialog
          group={editingGroup === 'new' ? undefined : editingGroup}
          availableBots={windowScoped ? bots : undefined}
          onClose={onCloseEditingGroup}
        />
      ) : null}
    </>
  )
}
