import { X } from 'lucide-react'
import { Button } from '@/components/ui/button'

export function NotificationDismissButton({
  label,
  disabled,
  onClick
}: {
  label: string
  disabled?: boolean
  onClick: () => void
}): React.JSX.Element {
  return (
    <Button
      type="button"
      data-close-button
      variant="ghost-muted"
      size="icon-toolbar"
      className="-my-1 -mr-1 ml-auto"
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
    >
      <X className="size-3.5" aria-hidden />
    </Button>
  )
}
