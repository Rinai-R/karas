import { defineFixture } from '../../../component-fixtures/component-fixture'
import { TooltipProvider } from '@/components/ui/tooltip'
import SidebarToolbar from './SidebarToolbar'

function SidebarFooter({ width }: { width: number }): React.JSX.Element {
  // Mirrors the sidebar shell: clipped column with the toolbar pinned to the bottom.
  return (
    <TooltipProvider>
      <div className="flex h-[120px] items-end" style={{ paddingLeft: 24 }}>
        <div
          data-sidebar-content-shell=""
          className="relative flex h-full flex-col overflow-hidden bg-worktree-sidebar"
          style={{ width }}
        >
          <div className="relative mt-auto shrink-0">
            <SidebarToolbar />
          </div>
        </div>
        <div className="h-full flex-1 bg-background" />
      </div>
    </TooltipProvider>
  )
}

export const standard = defineFixture({
  width: 520,
  render: () => <SidebarFooter width={280} />
})

export const narrow = defineFixture({
  width: 320,
  render: () => <SidebarFooter width={220} />
})
