import { useId } from 'react'
import { LoaderCircle, RefreshCw, ScrollText, Settings2, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Textarea } from '@/components/ui/textarea'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { Trans } from 'react-i18next'
import { i18n } from '@/i18n/i18n'
import { useTranslate } from '@/i18n/use-translate'

type DismissButtonProps = {
  onDismiss: () => void
}

function DismissButton({ onDismiss }: DismissButtonProps): React.JSX.Element {
  const t = useTranslate()
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant="ghost-muted"
          size="icon-toolbar"
          aria-label={t(
            'auto.components.sidebar.SetupScriptPromptCardViews.5bfd5c8779',
            'Dismiss setup scripts'
          )}
          className="-my-1 -mr-1.5"
          onClick={onDismiss}
        >
          <X className="size-3.5" />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="top" sideOffset={4}>
        {t('auto.components.sidebar.SetupScriptPromptCardViews.822ff300ad', 'Dismiss')}
      </TooltipContent>
    </Tooltip>
  )
}

export type DetectedSetupPreviewProps = {
  setup: string
  onSetupChange: (value: string) => void
  provenance: string | null
}

// Package-manager guesses only: imports are summarized in one line and reviewed in a dialog.
export function DetectedSetupPreview({
  setup,
  onSetupChange,
  provenance
}: DetectedSetupPreviewProps): React.JSX.Element {
  const t = useTranslate()
  const sourceId = useId()
  return (
    <div className="setup-script-prompt-command mt-3 flex min-h-9 items-start gap-1.5 rounded-md border border-worktree-sidebar-border px-2 py-1.5 focus-within:border-theme-accent/60 focus-within:ring-2 focus-within:ring-theme-accent/20">
      <span aria-hidden className="font-mono text-xs leading-5 text-muted-foreground select-none">
        $
      </span>
      <Textarea
        variant="composite"
        value={setup}
        aria-describedby={provenance ? sourceId : undefined}
        aria-label={t(
          'auto.components.sidebar.SetupScriptPromptCardViews.fdbc6cb064',
          'Detected setup script'
        )}
        onChange={(event) => onSetupChange(event.target.value)}
        spellCheck={false}
        rows={1}
        className="field-sizing-content max-h-20 min-h-5 flex-1 overscroll-contain"
      />
      {provenance ? (
        <>
          <span
            className="max-w-[42%] truncate text-2xs leading-5 text-muted-foreground"
            aria-hidden
            title={provenance}
          >
            {provenance}
          </span>
          <span id={sourceId} className="sr-only">
            <Trans
              i18n={i18n}
              defaults={t(
                'auto.components.sidebar.SetupScriptPromptCardViews.detectedFromSource',
                'Detected from <file>{{source}}</file>'
              )}
              values={{ source: provenance }}
              components={{ file: <code /> }}
            />
          </span>
        </>
      ) : null}
    </div>
  )
}

export type ReviewSetupActionProps = {
  onReview: () => void
}

export function ReviewSetupAction({ onReview }: ReviewSetupActionProps): React.JSX.Element {
  const t = useTranslate()
  return (
    <Button type="button" size="toolbar" className="mt-3 max-w-full self-end" onClick={onReview}>
      <ScrollText className="size-3.5" />
      <span className="truncate">
        {t(
          'auto.components.sidebar.SetupScriptPromptCardViews.reviewSetupScript',
          'Review setup script'
        )}
      </span>
    </Button>
  )
}

export type PackageManagerActionsProps = {
  hasCommand: boolean
  isSaving: boolean
  onSave: () => void
  onConfigure: () => void
}

export function PackageManagerActions({
  hasCommand,
  isSaving,
  onSave,
  onConfigure
}: PackageManagerActionsProps): React.JSX.Element {
  const t = useTranslate()
  return (
    <div className="mt-3 flex flex-wrap items-center justify-end gap-1">
      <Button
        type="button"
        variant="ghost-muted"
        size="toolbar"
        className="-ml-2 mr-auto max-w-full"
        onClick={onConfigure}
      >
        <Settings2 className="size-3.5" />
        <span className="truncate">
          {t('auto.components.sidebar.SetupScriptPromptCardViews.eefa756190', 'Configure manually')}
        </span>
      </Button>
      <Button
        type="button"
        size="toolbar"
        className="min-w-15 max-w-full"
        onClick={onSave}
        disabled={!hasCommand || isSaving}
        aria-busy={isSaving}
      >
        {isSaving ? (
          <LoaderCircle className="size-3.5 animate-spin motion-reduce:animate-none" />
        ) : null}
        {t('auto.components.sidebar.SetupScriptPromptCardViews.ca4efcbc25', 'Save')}
      </Button>
    </div>
  )
}

export type SetupScriptPromptBodyProps = {
  repoDisplayName: string
  isInspectionError: boolean
  sharedSetupIgnored: boolean
  isPackageManagerSuggestion: boolean
  candidateSource: string | null
}

export function SetupScriptPromptBody({
  repoDisplayName,
  isInspectionError,
  sharedSetupIgnored,
  isPackageManagerSuggestion,
  candidateSource
}: SetupScriptPromptBodyProps): React.JSX.Element {
  const t = useTranslate()
  if (isInspectionError) {
    return (
      <>
        {t(
          'auto.components.sidebar.SetupScriptPromptCardViews.0155fb9ed3',
          "Couldn't verify this repo's setup script right now."
        )}
      </>
    )
  }
  if (sharedSetupIgnored) {
    return (
      <Trans
        i18n={i18n}
        defaults={t(
          'auto.components.sidebar.SetupScriptPromptCardViews.ignoresSharedSetup',
          'This repo ignores shared <yaml>karas.yaml</yaml> setup scripts. Add a local command, or change the source in Settings.'
        )}
        components={{ yaml: <code /> }}
      />
    )
  }
  const sourceElement = <span className="break-words text-foreground" />
  if (isPackageManagerSuggestion) {
    return (
      <Trans
        i18n={i18n}
        defaults={t(
          'auto.components.sidebar.SetupScriptPromptCardViews.runForRepo',
          'Run when creating a <repo>{{name}}</repo> worktree'
        )}
        values={{ name: repoDisplayName }}
        components={{
          repo: (
            <bdi
              title={repoDisplayName}
              className="inline-block max-w-32 truncate align-bottom font-medium text-foreground"
            />
          )
        }}
      />
    )
  }
  if (candidateSource) {
    return (
      <Trans
        i18n={i18n}
        defaults={t(
          'auto.components.sidebar.SetupScriptPromptCardViews.foundSetupScriptIn',
          'Found a setup script in <file>{{source}}</file>.'
        )}
        values={{ source: candidateSource }}
        components={{ file: sourceElement }}
      />
    )
  }
  return (
    <>
      {t(
        'auto.components.sidebar.SetupScriptPromptCardViews.0a98169776',
        'Add a setup command to run when Karas creates new worktrees.'
      )}
    </>
  )
}

export type InspectionErrorActionsProps = {
  onRetry: () => void
  onConfigure: () => void
}

export function InspectionErrorActions({
  onRetry,
  onConfigure
}: InspectionErrorActionsProps): React.JSX.Element {
  const t = useTranslate()
  return (
    <div className="mt-3 flex flex-wrap items-center justify-end gap-1">
      <Button
        type="button"
        variant="ghost-muted"
        size="toolbar"
        className="-ml-2 mr-auto max-w-full"
        onClick={onConfigure}
      >
        <Settings2 className="size-3.5" />
        <span className="truncate">
          {t('auto.components.sidebar.SetupScriptPromptCardViews.31b8b01a45', 'Settings')}
        </span>
      </Button>
      <Button type="button" size="toolbar" className="max-w-full" onClick={onRetry}>
        <RefreshCw className="size-3.5" />
        <span className="truncate">
          {t('auto.components.sidebar.SetupScriptPromptCardViews.4a98f907ae', 'Retry')}
        </span>
      </Button>
    </div>
  )
}

export type ConfigureOnlyActionProps = {
  onConfigure: () => void
}

export function ConfigureOnlyAction({ onConfigure }: ConfigureOnlyActionProps): React.JSX.Element {
  const t = useTranslate()
  return (
    <Button type="button" size="toolbar" className="mt-3 max-w-full self-end" onClick={onConfigure}>
      <Settings2 className="size-3.5" />
      <span className="truncate">
        {t('auto.components.sidebar.SetupScriptPromptCardViews.3933401d28', 'Configure')}
      </span>
    </Button>
  )
}

export { DismissButton }
