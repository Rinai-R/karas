import { useRef, useState } from 'react'
import { ArrowRight, Ellipsis, History, ListChecks, Monitor, PanelRight, Plus } from 'lucide-react'
import type {
  TriggerSnapshot,
  TriggerTemplate
} from '../../../../../shared/automations/trigger-management'
import { openPluginsFromShortcut } from '@/components/app-rail/open-plugins-shortcut'
import { HostCombobox } from '@/components/host-picker/HostCombobox'
import {
  RailPageHeader,
  RailPageRefreshButton,
  RAIL_PAGE_HIDE_NARROW
} from '@/components/rail-page/RailPageHeader'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger
} from '@/components/ui/dialog'
import { DialogError } from '@/components/ui/dialog-parts'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger
} from '@/components/ui/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useTranslate } from '@/i18n/use-translate'
import type { AutomationHostCatalogEntry } from '../hosts/automation-host-catalog-types'
import { useTriggerCopy } from './trigger-copy'
import { templateIdentity } from './trigger-presentation'

type HeaderProps = {
  hosts: readonly AutomationHostCatalogEntry[]
  hostKey?: string
  onSelectHost: (key: string) => void
  onAutomations: () => void
  onRuns: () => void
  onToggleInspector: () => void
  inspectorOpen: boolean
  busy: boolean
  pending: boolean
  refresh: () => void
  templates?: TriggerTemplate[]
  onCreate: (template: TriggerTemplate) => Promise<TriggerSnapshot | undefined>
  nameRef: React.RefObject<HTMLInputElement | null>
  error?: string
}

function TemplatePicker({
  templates,
  onCreate,
  pending,
  nameRef,
  error
}: Pick<HeaderProps, 'templates' | 'onCreate' | 'pending' | 'nameRef' | 'error'>) {
  const c = useTriggerCopy()
  const [open, setOpen] = useState(false)
  const created = useRef(false)
  const create = async (template: TriggerTemplate): Promise<void> => {
    if ((await onCreate(template))?.createdId) {
      created.current = true
      setOpen(false)
    }
  }
  const builtin: TriggerTemplate[] = []
  const plugins: TriggerTemplate[] = []
  for (const template of templates ?? []) {
    if (template.id === 'builtin:schedule' || template.id === 'builtin:loop') {
      builtin.push(template)
    } else {
      plugins.push(template)
    }
  }
  const group = (heading: string, items: TriggerTemplate[]): React.ReactNode =>
    items.length > 0 && (
      <section>
        <h3 className="mb-1 px-2 text-xs font-medium text-muted-foreground">{heading}</h3>
        {items.map((template) => {
          const { Icon, label, description } = templateIdentity(template, c)
          return (
            <Button
              key={template.id}
              variant="ghost-inset"
              type="button"
              size="menu-launch"
              className="h-auto min-h-14 w-full justify-start text-left whitespace-normal"
              disabled={pending}
              data-testid={`trigger-template-${template.id}`}
              onClick={() => void create(template)}
            >
              <Icon className="mr-1 size-4.5 text-muted-foreground" />
              <span className="min-w-0 flex-1 py-2 wrap-anywhere">
                <span className="block font-medium">{label}</span>
                <span className="block text-xs font-normal text-muted-foreground">
                  {description}
                </span>
                {template.pluginId && (
                  <span className="block text-2xs font-normal text-muted-foreground">
                    {template.pluginId}
                  </span>
                )}
              </span>
              <Plus className="size-3.5 text-muted-foreground" />
            </Button>
          )
        })}
      </section>
    )
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button
          type="button"
          variant="theme-accent-soft"
          size="toolbar"
          data-testid="trigger-add"
          aria-label={c.add}
          disabled={pending || !templates}
        >
          <Plus />
          <span className={RAIL_PAGE_HIDE_NARROW}>{c.add}</span>
        </Button>
      </DialogTrigger>
      <DialogContent
        size="list"
        showCloseButton
        busy={pending}
        aria-describedby={undefined}
        className="max-w-[450px]"
        scrollable
        onCloseAutoFocus={(event) => {
          if (created.current) {
            created.current = false
            event.preventDefault()
            nameRef.current?.focus()
            nameRef.current?.select()
          }
        }}
      >
        <DialogHeader>
          <DialogTitle>{c.pick}</DialogTitle>
        </DialogHeader>
        {error && <DialogError>{error}</DialogError>}
        {group(c.builtin, builtin)}
        {group(c.plugins, plugins)}
        <div className="border-t border-border pt-2">
          <Button
            type="button"
            variant="theme-accent-link"
            size="sm"
            data-testid="trigger-manage-plugins"
            className="w-full justify-start"
            disabled={pending}
            onClick={() => {
              setOpen(false)
              openPluginsFromShortcut()
            }}
          >
            {c.manage}
            <ArrowRight className="size-3.5" />
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}

export function TriggerHeader(props: HeaderProps) {
  const {
    hosts,
    hostKey,
    onSelectHost,
    onAutomations,
    onRuns,
    busy,
    pending,
    refresh,
    inspectorOpen,
    onToggleInspector
  } = props
  const t = useTranslate()
  const c = useTriggerCopy()
  const more = t('auto.components.skills.SkillsPage.moreActions', 'More actions')
  return (
    <RailPageHeader
      title={c.title}
      headingProps={{ 'data-automations-page-title': '', tabIndex: -1 }}
      className="karas-trigger-header"
      actions={
        <>
          <TemplatePicker {...props} />
          <span className="mx-1 h-3.5 w-px bg-border @max-[28rem]/rail-page:hidden" />
          <HostCombobox
            value={hostKey ?? ''}
            onChange={onSelectHost}
            disabled={pending}
            variant="ghost-muted"
            size="toolbar"
            searchFrom={6}
            ariaLabel={t('auto.components.automations.AutomationRunsDashboard.host', 'Host')}
            placeholder={t(
              'auto.components.automations.createDestination.placeholder',
              'Select a host'
            )}
            options={hosts.map((host) => ({
              id: host.stableKey,
              label: host.label,
              triggerContent: (
                <>
                  <Monitor className="size-3.5" />
                  <span className="truncate @max-[28rem]/rail-page:hidden">{host.label}</span>
                </>
              )
            }))}
            className="w-auto max-w-40"
          />
          <span className="mx-1 h-3.5 w-px bg-border @max-[28rem]/rail-page:hidden" />
          <RailPageRefreshButton
            label={t('resourceManager.refresh', 'Refresh')}
            busy={busy}
            disabled={!hostKey || pending}
            onRefresh={refresh}
          />
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost"
                size="icon-toolbar"
                aria-label={more}
                data-testid="trigger-menu"
                data-rail-page-more=""
              >
                <Ellipsis />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem data-testid="trigger-legacy" onSelect={onAutomations}>
                <ListChecks />
                {c.legacy}
              </DropdownMenuItem>
              <DropdownMenuItem data-testid="trigger-runs" onSelect={onRuns}>
                <History />
                {c.runs}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                type="button"
                variant="ghost"
                size="icon-toolbar"
                data-testid="trigger-inspector-toggle"
                aria-label={c.inspector}
                aria-pressed={inspectorOpen}
                onClick={onToggleInspector}
              >
                <PanelRight />
              </Button>
            </TooltipTrigger>
            <TooltipContent>{c.inspector}</TooltipContent>
          </Tooltip>
        </>
      }
    />
  )
}
