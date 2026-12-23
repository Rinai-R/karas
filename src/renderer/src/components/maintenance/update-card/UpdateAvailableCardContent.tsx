import type { ChangelogData } from '../../../../../shared/updater/update-status-types'
import { Button } from '../../ui/button'
import { NotificationDismissButton } from '@/components/notifications/NotificationDismissButton'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { useTranslate } from '@/i18n/use-translate'
import { openAppHttpLink } from '@/lib/browser/navigation/app-http-link-open'

function isAnimatedGif(url: string | undefined): boolean {
  return typeof url === 'string' && url.toLowerCase().endsWith('.gif')
}

/** A package manager owns this install: the release is real but Karas can never apply it here. */
function ExternallyManagedNote(): React.JSX.Element {
  const t = useTranslate()
  return (
    <p className="text-xs leading-relaxed text-muted-foreground">
      {t(
        'auto.components.UpdateCard.7f1a4c9e02',
        'Your system package manager installed Karas, so update it from there — Karas cannot install this release itself.'
      )}
    </p>
  )
}

function UpdateActions({
  releaseUrl,
  externallyManaged,
  onUpdate
}: {
  releaseUrl?: string
  externallyManaged: boolean
  onUpdate: () => void
}): React.JSX.Element | null {
  const t = useTranslate()
  if (externallyManaged && !releaseUrl) {
    return null
  }
  return (
    <div className="flex flex-wrap items-center justify-end gap-2">
      {releaseUrl && (
        <Button
          type="button"
          size="sm"
          variant="ghost-muted"
          onClick={(event) => openAppHttpLink(releaseUrl, { event })}
        >
          {t('auto.components.UpdateCard.aad383aecc', 'Release notes')}
        </Button>
      )}
      {!externallyManaged && (
        <Button size="sm" onClick={onUpdate}>
          {t('auto.components.UpdateCard.ec8fe71cfc', 'Update')}
        </Button>
      )}
    </div>
  )
}

export function UpdateAvailableRichContent({
  release,
  releasesBehind,
  prefersReducedMotion,
  mediaFailed,
  mediaLoaded,
  onMediaError,
  onMediaLoad,
  onUpdate,
  onClose,
  externallyManaged = false
}: {
  release: NonNullable<ChangelogData['release']>
  releasesBehind: number | null
  prefersReducedMotion: boolean
  mediaFailed: boolean
  mediaLoaded: boolean
  onMediaError: () => void
  onMediaLoad: () => void
  onUpdate: () => void
  onClose: () => void
  externallyManaged?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const showMedia =
    release.mediaUrl && !mediaFailed && !(prefersReducedMotion && isAnimatedGif(release.mediaUrl))
  return (
    <div className="flex flex-col gap-3 p-4">
      <div className="flex items-start gap-2">
        <h3 className="text-sm font-semibold wrap-anywhere">
          {t('auto.components.UpdateCard.f58b5c57a6', 'New:')} {release.title}
        </h3>
        <NotificationDismissButton
          label={t('auto.components.UpdateCard.318d3b4bc7', 'Dismiss update')}
          onClick={onClose}
        />
      </div>
      {showMedia && (
        <div className="relative overflow-hidden rounded-md">
          {!mediaLoaded && (
            <div
              className="w-full bg-muted/50 animate-pulse rounded-md"
              style={{ aspectRatio: '16/9' }}
            />
          )}
          <img
            src={release.mediaUrl}
            alt=""
            className={`w-full rounded-md ${mediaLoaded ? '' : 'absolute inset-0'}`}
            style={!mediaLoaded ? { visibility: 'hidden' } : undefined}
            onError={onMediaError}
            onLoad={onMediaLoad}
          />
        </div>
      )}
      <p className="text-sm text-muted-foreground">
        {release.description}
        {releasesBehind !== null && releasesBehind > 1 && (
          <>
            {' '}
            <button
              type="button"
              className="text-xs text-muted-foreground/70 underline hover:text-foreground inline"
              onClick={(event) => openAppHttpLink(release.releaseNotesUrl, { event })}
            >
              {t(
                'auto.components.UpdateCard.moreSinceLastUpdate',
                '+{{count}} more since your last update',
                { count: releasesBehind - 1 }
              )}
            </button>
          </>
        )}
      </p>
      {externallyManaged && <ExternallyManagedNote />}
      <UpdateActions
        releaseUrl={release.releaseNotesUrl}
        externallyManaged={externallyManaged}
        onUpdate={onUpdate}
      />
    </div>
  )
}

export function UpdateAvailableSimpleContent({
  version,
  releaseUrl,
  onUpdate,
  onClose,
  externallyManaged = false
}: {
  version: string
  releaseUrl?: string
  onUpdate: () => void
  onClose: () => void
  externallyManaged?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  // The one-time tip carries the continuity note until seen; don't repeat it here.
  const reassuranceSeen = useAppStoreKey('updateReassuranceSeen')
  return (
    <div className="flex flex-col gap-2.5 p-3.5">
      <div className="flex items-start gap-2">
        <h3 className="text-sm font-semibold wrap-anywhere">
          {t('auto.components.UpdateCard.9abc59f814', 'Update Available')}
        </h3>
        <NotificationDismissButton
          label={t('auto.components.UpdateCard.318d3b4bc7', 'Dismiss update')}
          onClick={onClose}
        />
      </div>
      <p className="text-sm text-muted-foreground">
        {t('auto.components.UpdateCard.05ad78a6d1', 'Karas v{{value0}} is ready.', {
          value0: version
        })}
      </p>
      {externallyManaged ? (
        <ExternallyManagedNote />
      ) : (
        reassuranceSeen && (
          <p className="text-xs leading-relaxed text-muted-foreground">
            {t(
              'auto.components.UpdateCard.b1d867f4fb',
              "Your terminal sessions won't be interrupted during the update."
            )}
          </p>
        )
      )}
      <UpdateActions
        releaseUrl={releaseUrl}
        externallyManaged={externallyManaged}
        onUpdate={onUpdate}
      />
    </div>
  )
}
