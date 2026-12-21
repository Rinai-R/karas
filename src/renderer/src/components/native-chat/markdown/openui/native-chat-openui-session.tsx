import {
  createContext,
  useContext,
  useRef,
  useState,
  useSyncExternalStore,
  type SyntheticEvent
} from 'react'
import type { ActionEvent } from '@openuidev/react-lang'
import { useTranslate, type Translate } from '@/i18n/use-translate'
import { useAppStore } from '@/store/index'
import { NativeChatMcpAppChatContext } from '../../mcp-apps/native-chat-mcp-app-chat'
import { useNativeChatVisualOwner } from '../../media/visuals/native-chat-visual-owner'
import { NativeChatInSubagentSheet } from '../../subagents/native-chat-subagent-sheet-context'
import type { OpenUiBlockProps } from './NativeChatOpenUiBlock'
import { NativeChatOpenUiSessionId } from './openui-session-id'
import {
  openUiReceipt,
  openUiSubmission,
  sendOpenUiOnce,
  subscribeOpenUiReceipts,
  type OpenUiField,
  type OpenUiGesture,
  type Receipt
} from './openui-action'

type Problem = 'invalid' | 'tooLarge'
type ActionContext = {
  ready: boolean
  block: string | null
  submit: (key: string, gesture: OpenUiGesture, trigger: () => void) => Problem | undefined
}
export const OpenUiActions = createContext<ActionContext | null>(null)

// Recheck the live preference at dispatch, even if the card has not rerendered yet.
function canDispatchAction(event: Event | null): boolean {
  return Boolean(event?.eventPhase) && useAppStore.getState().settings?.nativeChatOpenUi === true
}

function dispatchAction(
  trigger: () => void,
  pending: { current: ((action: ActionEvent) => void) | null }
) {
  try {
    trigger()
  } finally {
    pending.current = null
  }
}

export function useOpenUiSession(
  { messageId, blockLine, source }: OpenUiBlockProps,
  ready: boolean
) {
  const chat = useContext(NativeChatMcpAppChatContext)
  const sessionId = useContext(NativeChatOpenUiSessionId)
  const owner = useNativeChatVisualOwner()
  const subagent = useContext(NativeChatInSubagentSheet)
  const block =
    owner && owner.sessionId === sessionId && !subagent && chat && !chat.awaitingUser
      ? JSON.stringify([owner.target, sessionId, messageId, blockLine]) + source
      : null
  const event = useRef<Event | null>(null)
  const pending = useRef<((action: ActionEvent) => void) | null>(null)
  function capture(e: SyntheticEvent) {
    event.current = e.nativeEvent.isTrusted ? e.nativeEvent : null
  }
  function onAction(action: ActionEvent) {
    const receive = pending.current
    pending.current = null
    receive?.(action)
  }
  const actions: ActionContext = {
    ready,
    block,
    submit(key, gesture, trigger) {
      // react-lang dispatches ContinueConversation synchronously inside triggerAction.
      // Ignore callbacks after dispatch, outside a trusted gesture, or after switching chats.
      const current = event.current
      event.current = null
      if (!ready || !block || !chat || !canDispatchAction(current)) {
        return
      }
      let problem: Problem | undefined
      pending.current = (action) => {
        const submission = openUiSubmission(action, gesture, messageId, blockLine)
        if (submission && 'text' in submission) {
          void sendOpenUiOnce(key, submission.text, chat.send)
        } else {
          problem = submission?.error
        }
      }
      dispatchAction(trigger, pending)
      return problem
    }
  }
  return { actions, capture, onAction }
}

function feedbackText(t: Translate, status: Receipt | Problem | 'unavailable') {
  switch (status) {
    case 'sending':
      return t('components.settings.nativeChat.openUiSending', 'Sending')
    case 'submitted':
      return t('components.settings.nativeChat.openUiSubmitted', 'Submitted')
    case 'notSent':
      return t('components.settings.nativeChat.openUiNotSent', 'Not sent. Try again.')
    case 'unknown':
      return t(
        'components.settings.nativeChat.openUiUnknown',
        'Delivery unknown. Check this chat before sending again.'
      )
    case 'unavailable':
      return t(
        'components.settings.nativeChat.openUiUnavailable',
        'Sending unavailable in this chat'
      )
    case 'invalid':
      return t('components.settings.nativeChat.openUiInvalidFields', 'Check the form fields')
    case 'tooLarge':
      return t('components.settings.nativeChat.openUiTooLarge', 'Submission exceeds 8 KiB')
  }
}

export function useOpenUiAction(form: string | null, label: string) {
  const t = useTranslate()
  const actions = useContext(OpenUiActions)
  const [problem, setProblem] = useState<Problem>()
  const key = actions?.block ? JSON.stringify([form, label]) + actions.block : null
  const read = () => (key ? openUiReceipt(key) : undefined)
  const receipt = useSyncExternalStore(subscribeOpenUiReceipts, read, read)
  const disabled =
    actions !== null && (!actions.ready || !key || (!!receipt && receipt !== 'notSent'))
  const status = actions?.ready && !key ? 'unavailable' : (problem ?? receipt)
  function submit(trigger: () => void, fields: readonly OpenUiField[] = []) {
    if (!actions) {
      trigger()
    } else if (!disabled && key) {
      setProblem(actions.submit(key, { form, label, fields }, trigger))
    }
  }
  const feedback = status ? (
    <div
      className="mt-1 text-xs text-muted-foreground"
      role="status"
      data-karas-openui-status={status}
    >
      {feedbackText(t, status)}
    </div>
  ) : null
  return { disabled, submit, feedback }
}
