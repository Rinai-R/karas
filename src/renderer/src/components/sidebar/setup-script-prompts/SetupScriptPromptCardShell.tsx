import { useState } from 'react'
import { SquareTerminal, TriangleAlert } from 'lucide-react'
import { Card } from '@/components/ui/card'
import { RepoBadgeMark } from '@/components/repo/RepoBadgeLabel'
import {
  ConfigureOnlyAction,
  DetectedSetupPreview,
  DismissButton,
  InspectionErrorActions,
  PackageManagerActions,
  ReviewSetupAction,
  SetupScriptPromptBody
} from './SetupScriptPromptCardViews'
import { SetupScriptReviewDialog } from './SetupScriptReviewDialog'
import { useTranslate } from '@/i18n/use-translate'
import type { DetectedSetupPreviewContent } from '@/runtime/repo-hooks/setup-script-prompt'

type SetupScriptPromptCardShellProps = {
  repoBadgeColor: string
  repoDisplayName: string
  isInspectionError: boolean
  sharedSetupIgnored: boolean
  isPackageManagerSuggestion: boolean
  candidateSource: string | null
  candidateProvenance: string | null
  detectedSetupPreview: DetectedSetupPreviewContent | null
  isImporting: boolean
  renderedStateOk: boolean
  onDismiss: () => void
  onRetryInspection: () => void
  onConfigure: () => void
  onImport: () => void
  onSetupDraftChange: (value: string) => void
}

export function SetupScriptPromptCardShell({
  repoBadgeColor,
  repoDisplayName,
  isInspectionError,
  sharedSetupIgnored,
  isPackageManagerSuggestion,
  candidateSource,
  candidateProvenance,
  detectedSetupPreview,
  isImporting,
  renderedStateOk,
  onDismiss,
  onRetryInspection,
  onConfigure,
  onImport,
  onSetupDraftChange
}: SetupScriptPromptCardShellProps): React.JSX.Element {
  const t = useTranslate()
  const [reviewOpen, setReviewOpen] = useState(false)
  const showDetected = !isInspectionError && !sharedSetupIgnored && detectedSetupPreview !== null
  const isImport = showDetected && !detectedSetupPreview.editable
  return (
    <div
      data-setup-script-prompt-layer=""
      className="pointer-events-none absolute inset-x-0 bottom-full z-40 px-3 pb-3"
    >
      <Card size="sidebar" className="pointer-events-auto">
        <div className="flex items-center gap-2">
          {isInspectionError ? (
            <TriangleAlert aria-hidden className="size-4 shrink-0 text-status-warning" />
          ) : (
            <SquareTerminal aria-hidden className="size-4 shrink-0" />
          )}
          <h2 className="min-w-0 flex-1 text-sm font-semibold leading-snug wrap-anywhere">
            {isImport
              ? t(
                  'auto.components.sidebar.SetupScriptPromptCard.importTitle',
                  'Import setup script'
                )
              : t('auto.components.sidebar.SetupScriptPromptCard.ff1e819a11', 'Add a setup script')}
          </h2>
          <DismissButton onDismiss={onDismiss} />
        </div>

        {isInspectionError || sharedSetupIgnored || !isPackageManagerSuggestion ? (
          <p className="mt-1 flex min-w-0 items-center gap-1.5 text-xs font-medium">
            <RepoBadgeMark color={repoBadgeColor} />
            <bdi className="truncate" title={repoDisplayName}>
              {repoDisplayName}
            </bdi>
          </p>
        ) : null}

        <p className="mt-1 text-xs leading-relaxed text-pretty wrap-anywhere text-muted-foreground">
          <SetupScriptPromptBody
            repoDisplayName={repoDisplayName}
            isInspectionError={isInspectionError}
            sharedSetupIgnored={sharedSetupIgnored}
            isPackageManagerSuggestion={isPackageManagerSuggestion}
            candidateSource={candidateProvenance ?? candidateSource}
          />
        </p>

        {showDetected && detectedSetupPreview.editable ? (
          <DetectedSetupPreview
            setup={detectedSetupPreview.setup}
            onSetupChange={onSetupDraftChange}
            provenance={candidateProvenance}
          />
        ) : null}

        {isInspectionError ? (
          <InspectionErrorActions onRetry={onRetryInspection} onConfigure={onConfigure} />
        ) : sharedSetupIgnored ? (
          <ConfigureOnlyAction onConfigure={onConfigure} />
        ) : detectedSetupPreview && isPackageManagerSuggestion ? (
          <PackageManagerActions
            hasCommand={detectedSetupPreview.setup.trim().length > 0}
            isSaving={isImporting}
            onSave={onImport}
            onConfigure={onConfigure}
          />
        ) : detectedSetupPreview ? (
          <ReviewSetupAction onReview={() => setReviewOpen(true)} />
        ) : renderedStateOk ? (
          <ConfigureOnlyAction onConfigure={onConfigure} />
        ) : null}
      </Card>
      {/* Imported scripts are saved verbatim, so saving happens from a dialog that can show all of the text. */}
      {isImport ? (
        <SetupScriptReviewDialog
          open={reviewOpen}
          onOpenChange={setReviewOpen}
          repoDisplayName={repoDisplayName}
          setup={detectedSetupPreview.setup}
          archive={detectedSetupPreview.archive}
          skippedFields={detectedSetupPreview.skippedFields}
          provenance={candidateProvenance}
          isSaving={isImporting}
          onSave={onImport}
        />
      ) : null}
    </div>
  )
}
