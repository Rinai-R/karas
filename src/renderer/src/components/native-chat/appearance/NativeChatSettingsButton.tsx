import { Minus, Plus, RotateCcw, Settings } from 'lucide-react'
import { useShallow } from '@/store/shallow'
import { useAppStoreFields } from '@/store/use-app-store-keys'
import { formatPrimaryShortcutLabel } from '@/lib/keyboard/useShortcutLabel'
import { useTranslate } from '@/i18n/use-translate'
import {
  DEFAULT_NATIVE_CHAT_FONT_SIZE,
  MAX_NATIVE_CHAT_FONT_SIZE,
  MIN_NATIVE_CHAT_FONT_SIZE,
  resolveNativeChatAppearanceSettings,
  resolveNativeChatFontSizes
} from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { Button } from '../../ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger
} from '../../ui/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '../../ui/tooltip'
import {
  chatTerminalControlledHint,
  getChatWidthOptions
} from '../../settings/appearance/chat/chat-appearance-search'
import { withWindowNativeChatFontSize } from './native-chat-appearance-style'
import { writeNativeChatAppearance } from './native-chat-appearance-write'
import { writeNativeChatFontSize } from './native-chat-font-size-write'
import {
  setNativeChatToolFlowMode,
  useNativeChatToolFlowMode,
  type NativeChatToolFlowMode
} from '../tools/flow/native-chat-tool-flow-mode'

// Mounted only while the menu is open so closed pane headers hold no settings subscriptions.
function NativeChatSettingsMenuItems(): React.JSX.Element {
  const t = useTranslate()
  const { nativeChatAppearance, windowNativeChatFontSize, terminalFontSize, keybindings } =
    useAppStoreFields(
      ['settings', 'nativeChatFontSize', 'keybindings'],
      useShallow((state) => ({
        nativeChatAppearance: state.settings?.nativeChatAppearance,
        windowNativeChatFontSize: state.nativeChatFontSize,
        terminalFontSize: state.settings?.nativeChatAppearance?.matchTerminalInterface
          ? state.settings.terminalFontSize
          : undefined,
        keybindings: state.keybindings
      }))
    )
  const effectiveAppearance = withWindowNativeChatFontSize(
    nativeChatAppearance,
    windowNativeChatFontSize
  )
  const { width } = resolveNativeChatAppearanceSettings(effectiveAppearance)
  const toolFlowMode = useNativeChatToolFlowMode()
  const toolFlowOptions: readonly { value: NativeChatToolFlowMode; label: string }[] = [
    {
      value: 'expanded',
      label: t('components.native-chat.toolFlow.optionExpanded', 'Expanded (All)')
    },
    {
      value: 'recent',
      label: t('components.native-chat.toolFlow.optionRecent', 'Recent (Last 2)')
    },
    {
      value: 'compact',
      label: t('components.native-chat.toolFlow.optionCompact', 'Compact')
    }
  ]
  const { fontSize, matching } = resolveNativeChatFontSizes({
    nativeChatAppearance: effectiveAppearance,
    terminalFontSize
  })
  const increaseShortcut = formatPrimaryShortcutLabel('zoom.in', keybindings)
  const decreaseShortcut = formatPrimaryShortcutLabel('zoom.out', keybindings)
  const resetShortcut = formatPrimaryShortcutLabel('zoom.reset', keybindings)
  const keepOpenAndStep =
    (action: 'increase' | 'decrease' | 'reset') =>
    (event: Event): void => {
      event.preventDefault()
      void writeNativeChatFontSize(action)
    }

  return (
    <>
      <DropdownMenuLabel>
        <span className="flex items-center justify-between gap-4">
          <span>{t('settings.appearance.chat.textSize', 'Text size')}</span>
          <span className="font-normal tabular-nums text-muted-foreground">
            {fontSize} {t('settings.appearance.chat.pixels', 'px')}
          </span>
        </span>
      </DropdownMenuLabel>
      <DropdownMenuItem
        disabled={matching || fontSize >= MAX_NATIVE_CHAT_FONT_SIZE}
        onSelect={keepOpenAndStep('increase')}
      >
        <Plus className="size-3.5" />
        <span>{t('settings.terminal.fontSize.increase', 'Increase font size')}</span>
        {increaseShortcut ? <DropdownMenuShortcut>{increaseShortcut}</DropdownMenuShortcut> : null}
      </DropdownMenuItem>
      <DropdownMenuItem
        disabled={matching || fontSize <= MIN_NATIVE_CHAT_FONT_SIZE}
        onSelect={keepOpenAndStep('decrease')}
      >
        <Minus className="size-3.5" />
        <span>{t('settings.terminal.fontSize.decrease', 'Decrease font size')}</span>
        {decreaseShortcut ? <DropdownMenuShortcut>{decreaseShortcut}</DropdownMenuShortcut> : null}
      </DropdownMenuItem>
      <DropdownMenuItem
        disabled={matching || fontSize === DEFAULT_NATIVE_CHAT_FONT_SIZE}
        onSelect={keepOpenAndStep('reset')}
      >
        <RotateCcw className="size-3.5" />
        <span>{t('settings.appearance.chat.reset', 'Reset')}</span>
        {resetShortcut ? <DropdownMenuShortcut>{resetShortcut}</DropdownMenuShortcut> : null}
      </DropdownMenuItem>
      {matching ? (
        <p className="px-2 py-1 text-2xs text-muted-foreground">{chatTerminalControlledHint(t)}</p>
      ) : null}
      <DropdownMenuSeparator />
      <DropdownMenuLabel>{t('settings.appearance.chat.width', 'Width')}</DropdownMenuLabel>
      <DropdownMenuRadioGroup value={width}>
        {getChatWidthOptions(t).map((option) => (
          <DropdownMenuRadioItem
            key={option.value}
            value={option.value}
            onSelect={() => {
              void writeNativeChatAppearance((current) => ({
                ...current,
                width: option.value,
                contentMaxWidthPx: undefined
              }))
            }}
          >
            {option.label}
          </DropdownMenuRadioItem>
        ))}
      </DropdownMenuRadioGroup>
      <DropdownMenuSeparator />
      <DropdownMenuLabel>
        {t('components.native-chat.toolFlow.label', 'Tool flow')}
      </DropdownMenuLabel>
      <DropdownMenuRadioGroup value={toolFlowMode}>
        {toolFlowOptions.map((option) => (
          <DropdownMenuRadioItem
            key={option.value}
            value={option.value}
            onSelect={() => {
              setNativeChatToolFlowMode(option.value)
            }}
          >
            {option.label}
          </DropdownMenuRadioItem>
        ))}
      </DropdownMenuRadioGroup>
    </>
  )
}

export function NativeChatSettingsButton(): React.JSX.Element {
  const t = useTranslate()
  const label = t('components.native-chat.settings', 'Chat settings')

  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger asChild>
          <DropdownMenuTrigger asChild>
            <Button
              type="button"
              variant="pane-title"
              size="icon-xs"
              aria-label={label}
              onClick={(event) => event.stopPropagation()}
            >
              <Settings className="size-3" />
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        <TooltipContent side="bottom" sideOffset={4}>
          {label}
        </TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end" onClick={(event) => event.stopPropagation()}>
        <NativeChatSettingsMenuItems />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
