import { useMemo, useRef } from 'react'
import { translate } from '@/i18n/i18n'
import {
  useConfirmationDialog,
  type ConfirmationDialogContextValue,
  type ConfirmationDialogOptions
} from '@/components/dismiss/confirmation/confirmation-dialog-context'
import type { VoiceSettings } from '../../../../shared/speech/speech-types'
import type { DictationInsertionTarget } from './dictation-insertion-target'
import { createDictationTranscriptDelivery } from './dictation-transcript-delivery'

/** Asks before dictated text goes into a terminal; undefined when the setting or the target needs no question. */
export function terminalInsertConfirmation(
  target: DictationInsertionTarget | null,
  voice: Pick<VoiceSettings, 'terminalConfirmBeforeInsert'>,
  confirm: ConfirmationDialogContextValue
): ((text: string) => Promise<boolean>) | undefined {
  if (target?.kind !== 'terminal' || !voice.terminalConfirmBeforeInsert) {
    return undefined
  }
  return (text) =>
    confirm({
      title: translate('settings.pages.voice.terminalInsertTitle', 'Insert into the terminal?'),
      description: text,
      // A transcript has no length limit; keep the buttons on screen.
      descriptionClassName: 'max-h-[50vh] overflow-y-auto whitespace-pre-wrap break-words',
      confirmLabel: translate('settings.pages.voice.terminalInsertConfirm', 'Insert'),
      // The Enter that queued the send may still be held when the question opens.
      ignoresOpeningGesture: true
    })
}

/** Deliveries that ask in the app dialog, and whether it is open: Esc then answers it instead of cancelling the session. */
export function useTerminalInsertQuestion() {
  const confirm = useConfirmationDialog()
  const openRef = useRef(false)
  return useMemo(() => {
    const ask = async (options: ConfirmationDialogOptions): Promise<boolean> => {
      openRef.current = true
      try {
        return await confirm(options)
      } finally {
        openRef.current = false
      }
    }
    return {
      isOpen: () => openRef.current,
      createDelivery: (
        hold: boolean,
        target: DictationInsertionTarget | null,
        voice: VoiceSettings
      ) => createDictationTranscriptDelivery(hold, terminalInsertConfirmation(target, voice, ask))
    }
  }, [confirm])
}
