import { ListCollapse, ListTree, Rows3 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useTranslate } from '@/i18n/use-translate'
import {
  nextNativeChatToolFlowMode,
  setNativeChatToolFlowMode,
  useNativeChatToolFlowMode
} from './native-chat-tool-flow-mode'

export function NativeChatToolFlowToggleButton(): React.JSX.Element {
  const t = useTranslate()
  const mode = useNativeChatToolFlowMode()
  const label =
    mode === 'expanded'
      ? t('components.native-chat.toolFlow.modeExpanded', 'Tool flow: Expanded (all)')
      : mode === 'recent'
        ? t('components.native-chat.toolFlow.modeRecent', 'Tool flow: Recent (last 2)')
        : t('components.native-chat.toolFlow.modeCompact', 'Tool flow: Compact')
  const Icon = mode === 'expanded' ? Rows3 : mode === 'recent' ? ListTree : ListCollapse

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
