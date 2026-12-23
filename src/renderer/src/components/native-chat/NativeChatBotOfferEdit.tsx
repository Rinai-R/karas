import { Pencil } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'

export function NativeChatBotOfferEdit({
  label,
  disabled,
  onEdit
}: {
  label: string
  disabled: boolean
  onEdit: () => void
}): React.JSX.Element {
  return (
    <Tooltip>
      <span className="-my-1 flex opacity-0 group-hover/card:opacity-100 group-focus-within/card:opacity-100 [@media(hover:none)]:opacity-100">
        <TooltipTrigger asChild>
          <Button
            type="button"
            variant="ghost-muted"
            size="icon-xs"
            aria-label={label}
            disabled={disabled}
            onClick={onEdit}
          >
            <Pencil aria-hidden />
          </Button>
        </TooltipTrigger>
      </span>
      <TooltipContent side="top" sideOffset={4}>
        {label}
      </TooltipContent>
    </Tooltip>
  )
}
