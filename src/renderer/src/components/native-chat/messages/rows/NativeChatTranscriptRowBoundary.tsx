import { AlertTriangle, RotateCw } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { RecoverableRenderErrorBoundary } from '@/components/error-boundaries/RecoverableRenderErrorBoundary'
import { useTranslate } from '@/i18n/use-translate'
import type { NativeChatTranscriptSlot } from '../../conversation/slots/native-chat-transcript-slots'
import { nativeChatSlotKey } from '../../conversation/slots/native-chat-transcript-slot-selection'
import {
  NATIVE_CHAT_TIMELINE_ICON_SLOT_CLASS,
  NATIVE_CHAT_TIMELINE_ROW_CLASS
} from '../events/native-chat-timeline-row'
import { NativeChatCopyButton } from '../actions/NativeChatCopyButton'

function RowErrorNotice({
  error,
  reset
}: {
  error: Error | null
  reset: () => void
}): React.JSX.Element {
  const t = useTranslate()
  const details = error ? `${error.name}: ${error.message}\n${error.stack ?? ''}`.trim() : ''
  return (
    <div role="alert" data-native-chat-row-error className={NATIVE_CHAT_TIMELINE_ROW_CLASS}>
      <span aria-hidden className={NATIVE_CHAT_TIMELINE_ICON_SLOT_CLASS}>
        <AlertTriangle className="size-3.5 text-destructive/80" />
      </span>
      <span className="min-w-0 flex-1 truncate" title={error?.message}>
        {t('components.native-chat.rowError.title', 'This message couldn’t be shown')}
      </span>
      {details ? (
        <NativeChatCopyButton
          text={details}
          label={t('components.native-chat.rowError.copyDetails', 'Copy error details')}
        />
      ) : null}
      <Button type="button" variant="ghost" size="xs" onClick={reset}>
        <RotateCw className="size-3" />
        {t('components.native-chat.rowError.retry', 'Retry')}
      </Button>
    </div>
  )
}

/** One row that fails to draw stays a one-line notice; without this, the crash climbs to the
 *  workbench boundary and blanks the whole workspace. A new revision of the row retries it. */
export function NativeChatTranscriptRowBoundary({
  slot,
  children
}: {
  slot: NativeChatTranscriptSlot
  children: React.ReactNode
}): React.JSX.Element {
  const revision = slot.kind === 'message' ? (slot.message.journalRevision ?? 0) : 0
  return (
    <RecoverableRenderErrorBoundary
      boundaryId="native-chat.transcript-row"
      surface="terminal-workbench"
      resetKey={`${nativeChatSlotKey(slot)}:${revision}`}
      fallback={(args) => <RowErrorNotice {...args} />}
    >
      {children}
    </RecoverableRenderErrorBoundary>
  )
}
