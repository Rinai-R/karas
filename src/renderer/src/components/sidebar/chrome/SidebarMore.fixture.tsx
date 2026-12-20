import { defineFixture } from '@/component-fixtures/component-fixture'
import { useRef } from 'react'
import { sidebarBlankMenu, type SidebarMoreHandle } from './SidebarMore'
import { useAppStore } from '@/store'
import { TooltipProvider } from '@/components/ui/tooltip'
import SidebarNav from './SidebarNav'
import SidebarToolbar from './SidebarToolbar'
import { sidebarPanels } from '../../app-rail/sidebar-panels'

function SidebarFrame(): React.JSX.Element {
  const menu = useRef<SidebarMoreHandle>(null)
  return (
    <TooltipProvider>
      <div className="flex h-[660px] bg-background">
        <div
          data-sidebar-content-shell=""
          onContextMenu={sidebarBlankMenu(menu)}
          className="flex w-[276px] flex-col bg-worktree-sidebar pt-12"
        >
          <SidebarNav menuRef={menu} />
          <div className="mt-auto">
            <SidebarToolbar
              boardTarget={null}
              workspaceBoardOpen={false}
              onWorkspaceBoardToggle={sidebarPanels.board.open}
            />
          </div>
        </div>
      </div>
    </TooltipProvider>
  )
}

function fixture(customize: boolean, all = false) {
  return defineFixture({
    width: 620,
    setup: () =>
      useAppStore.setState(({ settings }) =>
        settings
          ? {
              sidebarOpen: true,
              settings: {
                ...settings,
                botsEnabled: true,
                uiLanguage: all ? 'en' : 'zh',
                workspaceBoardAvailable: true,
                experimentalAppRail: true,
                showSkillsButton: all,
                showArtifactsButton: all,
                showMobileButton: all,
                showActivityButton: all,
                showPluginsButton: all,
                showWorkspaceBoardButton: all
              }
            }
          : {}
      ),
    render: () => <SidebarFrame />,
    interact: async (frame) => {
      const trigger = frame.querySelector<HTMLButtonElement>('[data-sidebar-more]')
      if (!trigger) {
        throw new Error('Missing More trigger')
      }
      trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
      await new Promise(requestAnimationFrame)
      if (customize) {
        const edit = document.querySelector<HTMLElement>(
          '[role="menu"] > [role="menuitem"]:last-child'
        )
        if (!edit) {
          throw new Error('Missing Customize action')
        }
        edit.click()
      }
    }
  })
}

export const more = fixture(false)
export const customize = fixture(true)
export const allShown = fixture(false, true)
