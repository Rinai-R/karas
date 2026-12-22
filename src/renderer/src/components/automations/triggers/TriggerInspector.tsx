import { useState } from 'react'
import { Check, Ellipsis, FlaskConical, Play } from 'lucide-react'
import type {
  TriggerRequest,
  TriggerSnapshot
} from '../../../../../shared/automations/trigger-management'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger
} from '@/components/ui/dialog'
import { DialogCancel, DialogError } from '@/components/ui/dialog-parts'
import { Input } from '@/components/ui/input'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { TriggerConfiguration } from './TriggerConfiguration'
import { TriggerSwitch, type TriggerSwitchProps } from './TriggerSourceRow'
import { useTriggerCopy } from './trigger-copy'
import {
  hasObsoleteFields,
  pluginFieldIssue,
  triggerPatch,
  type TriggerDraft
} from './trigger-draft'
import { sourceTitle, statusText, templateIdentity } from './trigger-presentation'

type InspectorProps = TriggerSwitchProps & {
  bots: TriggerSnapshot['bots']
  draft: TriggerDraft
  setDraft: React.Dispatch<React.SetStateAction<TriggerDraft>>
  send: (request: TriggerRequest) => Promise<TriggerSnapshot | undefined>
  result?: string
  error?: string
  nameRef: React.Ref<HTMLInputElement>
}

export function TriggerInspector({
  bots,
  draft,
  setDraft,
  send,
  result,
  error,
  nameRef,
  ...props
}: InspectorProps) {
  const { source, template, dirty, busy } = props
  const { id, config, pluginId, pluginVersion, shadow } = source
  const [deleting, setDeleting] = useState(false)
  const c = useTriggerCopy()
  const { Icon, label } = templateIdentity(template ?? source, c)
  const subtitle = pluginId
    ? [pluginId, pluginVersion && `v${pluginVersion}`].filter(Boolean).join(' · ')
    : `${c.builtin} · ${label}`
  const title = sourceTitle(source, c)
  const name = draft.name ?? title
  const unavailable = source.health === 'plugin unavailable'
  const disabled = busy || unavailable
  const incomplete = template?.configFields?.some((field) => {
    const edit = draft.pluginConfig?.[field.key]
    return pluginFieldIssue(
      field,
      edit === undefined ? (config.pluginConfig?.[field.key] ?? field.defaultValue) : edit
    )
  })
  const needsSave = dirty || hasObsoleteFields(source, template)
  const canSave = !disabled && needsSave && !incomplete && !!name.trim()
  const canTest = !disabled && !needsSave && !incomplete
  const hasBot = bots.some((bot) => bot.id === config.botId)
  const counts = result?.match(/^(\d+) accepted · (\d+) duplicate/)
  const save = async (event: React.FormEvent<HTMLFormElement>): Promise<void> => {
    event.preventDefault()
    if (!canSave) {
      return
    }
    if (await send({ op: 'configure', id, patch: triggerPatch(draft, source, template) })) {
      setDraft({})
    }
  }
  return (
    <aside
      data-testid="trigger-inspector"
      data-source={id}
      aria-label={title}
      className="karas-trigger-inspector min-w-0 border-l border-border"
    >
      <form className="flex h-full min-h-0 flex-col" onSubmit={(event) => void save(event)}>
        <div className="karas-trigger-editor scrollbar-sleek min-h-0 flex-1 overflow-auto px-5 pb-4">
          <div className="flex min-h-18 items-center gap-2.5">
            <Icon className="size-4.5 shrink-0 text-muted-foreground" />
            <div className="min-w-0 flex-1">
              <Input
                ref={nameRef}
                data-testid="trigger-name"
                variant="identity-compact"
                aria-label={c.instance}
                required
                maxLength={128}
                value={name}
                aria-invalid={!name.trim()}
                disabled={disabled}
                onChange={(event) => {
                  const next = event.target.value
                  const updated: TriggerDraft = { ...draft, name: next }
                  if (next === title) {
                    delete updated.name
                  }
                  setDraft(updated)
                }}
              />
              <p className="truncate text-2xs text-muted-foreground" title={subtitle}>
                {subtitle}
              </p>
            </div>
            {source.removable && (
              <Dialog open={deleting} onOpenChange={setDeleting}>
                <Tooltip>
                  <DialogTrigger asChild>
                    <TooltipTrigger asChild>
                      <Button
                        type="button"
                        variant="ghost-muted"
                        size="icon-toolbar"
                        data-testid="trigger-delete"
                        aria-label={c.remove}
                        disabled={busy}
                      >
                        <Ellipsis />
                      </Button>
                    </TooltipTrigger>
                  </DialogTrigger>
                  <TooltipContent>{c.remove}</TooltipContent>
                </Tooltip>
                <DialogContent size="confirm" initialFocus="cancel" busy={busy}>
                  <DialogHeader>
                    <DialogTitle>{c.remove}</DialogTitle>
                    <DialogDescription className="wrap-anywhere">
                      {c.removeHint.replace('{name}', title)}
                    </DialogDescription>
                  </DialogHeader>
                  {error && <DialogError>{error}</DialogError>}
                  <DialogFooter>
                    <DialogCancel>{c.cancel}</DialogCancel>
                    <Button
                      type="button"
                      variant="destructive"
                      size="sm"
                      data-testid="trigger-confirm-delete"
                      disabled={busy}
                      onClick={() => void send({ op: 'delete', id })}
                    >
                      {c.remove}
                    </Button>
                  </DialogFooter>
                </DialogContent>
              </Dialog>
            )}
            <TriggerSwitch {...props} />
          </div>
          {!name.trim() && (
            <p role="alert" className="mb-3 text-xs text-destructive">
              {c.invalidName}
            </p>
          )}
          {statusText(source.health, c) === c.needsAttention && (
            <p role="alert" className="mb-3 text-xs wrap-anywhere text-destructive">
              {source.health}
            </p>
          )}
          {unavailable ? (
            <p role="alert" className="text-sm text-muted-foreground">
              {c.unavailable}
            </p>
          ) : (
            <TriggerConfiguration
              source={source}
              template={template}
              bots={bots}
              draft={draft}
              setDraft={setDraft}
              disabled={disabled}
            />
          )}
          {source.cursor && (
            <details className="pt-2 text-xs text-muted-foreground">
              <summary className="cursor-pointer">{c.historyCursor}</summary>
              <pre
                data-testid="trigger-cursor"
                className="scrollbar-sleek mt-2 max-h-24 overflow-auto font-mono wrap-anywhere whitespace-pre-wrap select-text"
              >
                {source.cursor}
              </pre>
            </details>
          )}
        </div>
        <footer className="shrink-0 border-t border-border px-4 py-3">
          {error && !deleting && (
            <p role="alert" className="mb-2 text-xs wrap-anywhere text-destructive select-text">
              {error}
            </p>
          )}
          {result && (
            <p
              role="status"
              data-testid="trigger-result"
              className="mb-2 text-xs wrap-anywhere text-muted-foreground"
            >
              {counts
                ? c.resultCount.replace('{accepted}', counts[1]).replace('{duplicate}', counts[2])
                : result}
            </p>
          )}
          <div className="flex flex-wrap items-center gap-1">
            <Button
              type="button"
              size="toolbar"
              variant="secondary"
              data-testid="trigger-dry-run"
              disabled={!canTest}
              title={needsSave ? c.saveFirst : c.emptyHint}
              onClick={() => void send({ op: 'test', id, dryRun: true })}
            >
              <FlaskConical className="size-3.5" />
              {c.previewAction}
            </Button>
            <Button
              type="button"
              size="toolbar"
              variant="ghost"
              data-testid="trigger-test"
              title={
                needsSave
                  ? c.saveFirst
                  : !source.enabled
                    ? c.enableFirst
                    : shadow
                      ? c.shadowNote
                      : !hasBot
                        ? c.configChooseBot
                        : c.creates
              }
              disabled={!canTest || !source.enabled || (!shadow && !hasBot)}
              onClick={() => void send({ op: 'test', id, dryRun: false })}
            >
              <Play className="size-3.5" />
              {c.simulateAction}
            </Button>
            <div className="ml-auto flex items-center gap-1">
              {dirty && (
                <Button
                  type="button"
                  size="toolbar"
                  variant="ghost-muted"
                  data-testid="trigger-discard"
                  disabled={busy}
                  onClick={() => setDraft({})}
                >
                  {c.discard}
                </Button>
              )}
              <Button
                type="submit"
                size="toolbar"
                variant={needsSave ? 'theme-accent' : 'ghost-muted'}
                data-testid="trigger-save"
                disabled={!canSave}
              >
                {!needsSave && <Check className="size-3.5" />}
                <span aria-live="polite">{needsSave ? c.save : c.savedNotice}</span>
              </Button>
            </div>
          </div>
        </footer>
      </form>
    </aside>
  )
}
