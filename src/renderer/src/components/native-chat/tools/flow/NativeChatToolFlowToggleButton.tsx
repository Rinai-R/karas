import { Activity, ListCollapse, ListTree, Rows3 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useTranslate } from '@/i18n/use-translate'
import { nextNativeChatToolFlowMode } from './native-chat-tool-flow-mode'
import { nativeChatToolFlowStateLabel } from './native-chat-tool-flow-labels'
import { setNativeChatToolFlowMode, useNativeChatToolFlow } from './use-native-chat-tool-flow'

const MODE_ICONS = {
  expanded: Rows3,
  running: Activity,
  recent: ListTree,
  compact: ListCollapse
} as const

export function NativeChatToolFlowToggleButton(): React.JSX.Element {
  const t = useTranslate()
  const { toolFlowMode: mode, toolFlowRecentCount } = useNativeChatToolFlow()
  const label = nativeChatToolFlowStateLabel(mode, toolFlowRecentCount, t)
  const Icon = MODE_ICONS[mode]

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant="pane-title"
          size="icon-xs"
          aria-label={label}
          data-native-chat-tool-flow-mode={mode}
          onClick={(event) => {
            event.stopPropagation()
            setNativeChatToolFlowMode(nextNativeChatToolFlowMode(mode))
          }}
        >
          <Icon className="size-3" />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="bottom" sideOffset={4}>
        {label}
      </TooltipContent>
    </Tooltip>
  )
}
