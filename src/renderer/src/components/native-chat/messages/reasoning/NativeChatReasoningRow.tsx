import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { translate } from '@/i18n/i18n'
import { useTranslate, type Translate } from '@/i18n/use-translate'
import type { NativeChatMessage } from '../../../../../../shared/native-chat/native-chat-types'
import {
  nativeChatReasoningDisclosureKey,
  nativeChatReasoningHeadline,
  type NativeChatReasoningHeadline
} from '../../../../../../shared/native-chat/transcript/row-content/native-chat-reasoning-row'
import {
  NativeChatReasoningBody,
  NativeChatReasoningChevron
} from './NativeChatReasoningDisclosure'
import { NativeChatToolRunIcon } from '../../tools/lines/NativeChatToolIcon'
import { useNativeChatDisclosure } from '../disclosure/native-chat-disclosure-store'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { resolveNativeChatReasoningDisplay } from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { NATIVE_CHAT_TIMELINE_ICON_SLOT_CLASS } from '../events/native-chat-timeline-row'
import {
  NativeChatReplyRevealsContext,
  useNativeChatHeldReveals
} from '../../markdown/native-chat-reply-reveals'
import {
  drawsNativeChatToolFlowCards,
  type NativeChatToolFlowMode
} from '../../tools/flow/native-chat-tool-flow-mode'

function translatedHeadline(
  headline: NativeChatReasoningHeadline,
  t: Translate = translate
): string {
  if (headline.kind === 'thoughtFor') {
    return t('components.native-chat.thoughtForDuration', 'Thought for {{duration}}', {
      duration: headline.duration
    })
  }
  return headline.kind === 'thought'
    ? t('components.native-chat.thought', 'Thought')
    : t('components.native-chat.reasoning', 'Reasoning')
}

export function NativeChatReasoningRow({
  message,
  markdown,
  turnIsWorking = false,
  flowMode,
  initialOpen
}: {
  message: Pick<
    NativeChatMessage,
    'id' | 'role' | 'state' | 'completedAt' | 'timestamp' | 'journalRevision'
  >
  markdown: string
  /** The row's own turn (or subagent) is still running; an open row there has not ended. */
  turnIsWorking?: boolean
  flowMode?: NativeChatToolFlowMode
  initialOpen?: boolean
}): React.JSX.Element | null {
  const t = useTranslate()
  const inFlow = drawsNativeChatToolFlowCards(flowMode)
  const startsExpanded = useAppStoreKey(
    'settings',
    (settings) =>
      resolveNativeChatReasoningDisplay(settings?.nativeChatReasoningDisplay) === 'expanded'
  )
  const baseDisclosureKey = nativeChatReasoningDisclosureKey(message.id)
  const disclosureKey = inFlow ? `${baseDisclosureKey}:${flowMode}` : baseDisclosureKey
  const disclosure = useNativeChatDisclosure(
    disclosureKey,
    initialOpen ?? (startsExpanded || !inFlow || turnIsWorking)
  )
  // Held outside the collapsible body, so collapsing and reopening a streaming thought resumes its reveal.
  const heldReveals = useNativeChatHeldReveals(baseDisclosureKey)
  if (!markdown.trim()) {
    return null
  }
  const label = t('components.native-chat.reasoning', 'Reasoning')
  const newline = inFlow && !turnIsWorking ? markdown.indexOf('\n') : -1
  const summary =
    newline > 0 && newline <= 72 && markdown.slice(newline).trim()
      ? markdown
          .slice(0, newline)
          .replace(/^#+\s*|\*\*/g, '')
          .trim()
      : ''
  const headline = translatedHeadline(
    nativeChatReasoningHeadline(message, { live: turnIsWorking }),
    t
  )

  return (
    <div data-native-chat-reasoning className="min-w-0 text-sm text-chat-foreground-faint">
      <Collapsible open={disclosure.open} onOpenChange={disclosure.setOpen}>
        <CollapsibleTrigger asChild>
          <button
            type="button"
            className="group/reasoning -mx-1.5 flex min-h-6 w-[calc(100%+0.75rem)] min-w-0 items-center gap-2 rounded-md px-1.5 py-0.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
          >
            {headline === label ? null : <span className="sr-only">{label}: </span>}
            <span className={NATIVE_CHAT_TIMELINE_ICON_SLOT_CLASS}>
              <NativeChatToolRunIcon iconName="brain" className="text-chat-foreground-faint" />
            </span>
            <span className="min-w-0 truncate text-sm leading-relaxed text-chat-foreground-faint transition-colors group-hover/reasoning:text-chat-foreground">
              {summary || headline}
            </span>
            <NativeChatReasoningChevron />
          </button>
        </CollapsibleTrigger>
        <CollapsibleContent animation="height">
          <NativeChatReplyRevealsContext.Provider value={heldReveals}>
            <div className="ml-2 border-l border-chat-code-border">
              <NativeChatReasoningBody
                rowKey={baseDisclosureKey}
                markdown={summary ? markdown.slice(newline + 1) : markdown}
                streaming={turnIsWorking && message.state !== 'completed'}
                savedRevision={message.journalRevision}
              />
            </div>
          </NativeChatReplyRevealsContext.Provider>
        </CollapsibleContent>
      </Collapsible>
    </div>
  )
}
