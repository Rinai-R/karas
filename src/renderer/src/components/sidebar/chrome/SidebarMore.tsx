import React, { useLayoutEffect, useRef, useState } from 'react'
import { Check, ChevronLeft, ChevronRight, Ellipsis, SlidersHorizontal } from 'lucide-react'
import { useTranslate } from '@/i18n/use-translate'
import { useMenuHeldInPlace } from '../../app-rail/app-rail-menu-focus'
import { useAppStore } from '@/store'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { Popover, PopoverAnchor } from '@/components/ui/popover'
import { lazyWithRetry } from '@/app-shell/startup/lazy-with-retry'
import { selectActivityInboxEnabled } from '@/lib/activity-center-enabled'
import { cn } from '@/lib/class-names'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger
} from '@/components/ui/dropdown-menu'
import {
  morePanelIds,
  resetSidebarPanels,
  setPanelShown,
  sidebarPanels,
  type SidebarPanelId
} from '../../app-rail/sidebar-panels'

const Intro = lazyWithRetry(
  () =>
    import('./AgentsSidebarIntroPopoverContent').then((m) => ({
      default: m.AgentsSidebarIntroPopoverContent
    })),
  { reloadKey: 'agents-sidebar-intro-popover-content' }
)

export type SidebarMoreHandle = { customize: () => void }

export function sidebarBlankMenu(
  ref: React.RefObject<SidebarMoreHandle | null>
): React.MouseEventHandler<HTMLDivElement> {
  return (event) => {
    const target = event.target
    if (
      event.defaultPrevented ||
      !(target instanceof HTMLElement) ||
      !event.currentTarget.contains(target)
    ) {
      return
    }
    if (
      target.closest(
        'button, a, input, textarea, [role], [contenteditable], [data-slot="context-menu-trigger"], [data-worktree-card-hover-trigger]'
      )
    ) {
      return
    }
    event.preventDefault()
    ref.current?.customize()
  }
}

export function SidebarMore({
  available,
  shown,
  onActivate,
  menuRef,
  children
}: {
  available: SidebarPanelId[]
  shown: SidebarPanelId[]
  onActivate: (id: SidebarPanelId) => void
  menuRef?: React.Ref<SidebarMoreHandle>
  children?: React.ReactNode
}): React.JSX.Element {
  const t = useTranslate()
  const [page, setPage] = useState<'more' | 'edit' | null>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const first = useRef<HTMLDivElement>(null)
  const switched = useRef(false)
  const editing = page === 'edit'
  const placement = useMenuHeldInPlace(page !== null, trigger, shown.length)
  const [offset, setOffset] = useState(24)
  useLayoutEffect(() => {
    if (!page) {
      return
    }
    const align = (): void => {
      const edge = trigger.current?.getBoundingClientRect().right ?? 0
      setOffset(Math.min(24, window.innerWidth - edge - 182 - 8))
    }
    align()
    window.addEventListener('resize', align)
    return () => window.removeEventListener('resize', align)
  }, [page])
  const ids = editing ? available : morePanelIds(available, shown)
  const more = t('appRail.more', 'More')
  const title = t('sidebarPanels.title', 'Sidebar panels')
  const intro = useAppStoreKey(
    'settings',
    (settings) =>
      settings?.agentsSidebarMigratedFromExperimental === true &&
      !settings.agentsSidebarIntroShown &&
      !selectActivityInboxEnabled({ settings })
  )
  const introTitleId = React.useId()
  const introDescriptionId = React.useId()
  const dismiss = (): void => {
    void useAppStore.getState().updateSettings({ agentsSidebarIntroShown: true })
  }
  React.useImperativeHandle(
    menuRef,
    () => ({
      customize: () => {
        trigger.current?.scrollIntoView({ block: 'nearest' })
        setPage('edit')
      }
    }),
    []
  )
  useLayoutEffect(() => {
    if (switched.current && page) {
      first.current?.focus()
    }
    switched.current = false
  }, [page])
  const switchPage = (event: Event): void => {
    event.preventDefault()
    switched.current = true
    setPage(editing ? 'more' : 'edit')
  }
  const reset = t('sidebarPanels.reset', 'Reset defaults')
  const appearance = t('sidebarPanels.appearance', 'Appearance')
  return (
    <DropdownMenu
      modal={false}
      open={page !== null}
      onOpenChange={(open) => setPage(open ? 'more' : null)}
    >
      <Popover
        open={intro && !page}
        onOpenChange={(open) => {
          if (!open) {
            dismiss()
          }
        }}
      >
        <PopoverAnchor asChild>
          <DropdownMenuTrigger asChild>
            <button
              ref={trigger}
              type="button"
              aria-label={more}
              data-sidebar-more=""
              className="relative flex h-[35px] w-full items-center gap-2.5 rounded-lg px-2.5 text-[13px] hover:bg-worktree-sidebar-foreground/5 data-[state=open]:bg-worktree-sidebar-foreground/8"
            >
              <Ellipsis className="size-4 opacity-75" />
              {more}
              {children}
              <ChevronRight className="ml-auto size-3.5 opacity-65" />
            </button>
          </DropdownMenuTrigger>
        </PopoverAnchor>
        {intro ? (
          <React.Suspense fallback={null}>
            <Intro
              introTitleId={introTitleId}
              introDescriptionId={introDescriptionId}
              onAcknowledge={dismiss}
            />
          </React.Suspense>
        ) : null}
      </Popover>
      <DropdownMenuContent
        aria-label={editing ? title : more}
        data-sidebar-more-menu=""
        side="right"
        align="start"
        sideOffset={offset}
        collisionPadding={8}
        {...placement}
        loop
        className="w-[182px] min-w-0 max-w-[calc(100vw-16px)]"
      >
        {editing ? (
          <>
            <div className="flex items-center">
              <DropdownMenuItem
                ref={first}
                aria-label={t('sidebarPanels.back', 'Back to More')}
                onSelect={switchPage}
                className="min-w-0 flex-1"
              >
                <ChevronLeft className="size-3.5" />
                <span className="truncate">{title}</span>
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => setPage(null)}>
                {t('sidebarPanels.done', 'Done')}
              </DropdownMenuItem>
            </div>
            <DropdownMenuSeparator className="my-1" />
          </>
        ) : null}
        {(['tools', 'workspace'] as const).map((group) => {
          const rows = ids.filter((id) => sidebarPanels[id].group === group)
          if (!rows.length) {
            return null
          }
          return (
            <React.Fragment key={group}>
              {rows[0] !== ids[0] ? <DropdownMenuSeparator className="my-1" /> : null}
              <DropdownMenuLabel variant="create">
                {group === 'tools'
                  ? t('sidebarPanels.tools', 'Tools')
                  : t('sidebarPanels.workspace', 'Workspace and devices')}
              </DropdownMenuLabel>
              {rows.map((id) => {
                const { icon: Icon, label } = sidebarPanels[id]
                const checked = shown.includes(id)
                const text =
                  !editing && id === 'projects' && !checked
                    ? t('sidebarPanels.showProjects', 'Show projects')
                    : label(t)
                return (
                  <DropdownMenuItem
                    key={id}
                    ref={!editing && id === ids[0] ? first : undefined}
                    role={editing ? 'menuitemcheckbox' : 'menuitem'}
                    aria-checked={editing ? checked : undefined}
                    textValue={text}
                    variant="combobox"
                    onSelect={(event) => {
                      if (!editing) {
                        onActivate(id)
                        return
                      }
                      event.preventDefault()
                      setPanelShown(useAppStore.getState(), id, !checked)
                    }}
                  >
                    <Icon className="size-3.5 shrink-0 opacity-75" strokeWidth={1.7} />
                    <span className="min-w-0 flex-1 truncate">{text}</span>
                    {editing ? (
                      <span
                        aria-hidden
                        className={cn(
                          'grid size-3.5 shrink-0 place-items-center rounded border border-foreground/25',
                          checked && 'border-primary bg-primary text-primary-foreground'
                        )}
                      >
                        {checked ? (
                          <Check className="size-3 text-primary-foreground!" strokeWidth={2.25} />
                        ) : null}
                      </span>
                    ) : null}
                  </DropdownMenuItem>
                )
              })}
            </React.Fragment>
          )
        })}
        <DropdownMenuSeparator className="my-1" />
        {editing ? (
          <div data-sidebar-more-footer="" className="flex justify-between">
            <DropdownMenuItem
              onSelect={(event) => {
                event.preventDefault()
                resetSidebarPanels(useAppStore.getState(), available)
              }}
            >
              {reset}
            </DropdownMenuItem>
            <DropdownMenuItem
              onSelect={() => {
                const state = useAppStore.getState()
                state.openSettingsTarget({
                  pane: 'appearance',
                  repoId: null,
                  sectionId: 'sidebar-panels',
                  focusFirstControl: true
                })
                state.openSettingsPage()
              }}
            >
              {appearance}
              <ChevronRight className="size-3" />
            </DropdownMenuItem>
          </div>
        ) : (
          <DropdownMenuItem variant="combobox" onSelect={switchPage}>
            <SlidersHorizontal className="size-3.5 opacity-75" />
            {t('sidebarPanels.customize', 'Customize sidebar…')}
          </DropdownMenuItem>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
