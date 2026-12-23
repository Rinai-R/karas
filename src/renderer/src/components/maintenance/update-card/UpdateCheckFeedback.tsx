import { AlertCircle, Check, Loader2 } from 'lucide-react'
import { NotificationDismissButton } from '@/components/notifications/NotificationDismissButton'
import { useTranslate } from '@/i18n/use-translate'
import { openAppHttpLink } from '@/lib/browser/navigation/app-http-link-open'

export function UpdateCheckFeedback({
  icon,
  text,
  onClose,
  action
}: {
  icon: 'spinner' | 'check' | 'error'
  text: string
  onClose?: () => void
  action?: { label: string; url: string }
}): React.JSX.Element {
  const t = useTranslate()
  return (
    <div className="flex items-center gap-3 p-3">
      <div className="shrink-0 text-muted-foreground">
        {icon === 'spinner' && (
          <Loader2 className="size-4 animate-spin motion-reduce:animate-none" />
        )}
        {icon === 'check' && <Check className="size-4 text-status-success" />}
        {icon === 'error' && <AlertCircle className="size-4 text-destructive" />}
      </div>
      <div className="flex-1 min-w-0">
        <p className="text-sm wrap-anywhere">{text}</p>
        {action && (
          <button
            type="button"
            className="text-xs text-muted-foreground underline hover:text-foreground mt-0.5"
            onClick={(event) => openAppHttpLink(action.url, { event })}
          >
            {action.label}
          </button>
        )}
      </div>
      {onClose && (
        <NotificationDismissButton
          label={t('auto.components.UpdateCard.a726967bd3', 'Dismiss')}
          onClick={onClose}
        />
      )}
    </div>
  )
}
