import type React from 'react'
import type { AppChromeLayout } from './use-app-chrome-layout'

/** Keep the list mounted in one slot across tool pages, including while collapsed. */
export function AppShellLeftColumn({
  layout,
  titlebarLeftControls,
  list
}: {
  layout: Pick<
    AppChromeLayout,
    'showSidebar' | 'sidebarOpen' | 'leftTitlebarChromeLayout' | 'leftSidebarStyle'
  >
  titlebarLeftControls: React.ReactNode
  list: React.ReactNode
}): React.JSX.Element | null {
  if (!layout.showSidebar) {
    return null
  }
  const { shouldMount, isFloating } = layout.leftTitlebarChromeLayout
  return (
    <div
      data-app-left-column=""
      data-sidebar-tinted={layout.sidebarOpen && layout.leftSidebarStyle ? '' : undefined}
      className={`flex min-h-0 flex-col shrink-0${layout.sidebarOpen ? '' : ' relative w-0 overflow-visible'}`}
    >
      {shouldMount ? (
        <div
          className={
            isFloating
              ? 'titlebar-left titlebar-left-floating absolute top-0 left-0 z-10 w-max border-r border-border'
              : 'titlebar-left'
          }
          style={layout.sidebarOpen ? { ...layout.leftSidebarStyle, width: '100%' } : undefined}
        >
          {titlebarLeftControls}
        </div>
      ) : null}
      <div data-left-column-list="" className="flex min-h-0 flex-1">
        {list}
      </div>
    </div>
  )
}
