// @protected-copy scope=file
import { useId } from 'react'
import { ImeInput } from '@/lib/text-input/ime/ime-text-field'
import { cn } from '@/lib/class-names'
import { useTranslate } from '@/i18n/use-translate'
import { BOT_NAME_MAX_LENGTH } from '../../../../shared/bot-types'
import { BARE_HEADING_CLASS, FIELD_ERROR } from './new-bot-bare-fields'

export function NewBotNameField({
  nameRef,
  name,
  submitted,
  setName
}: {
  nameRef: React.RefObject<HTMLInputElement | null>
  name: string
  submitted: boolean
  setName: (value: string) => void
}): React.JSX.Element {
  const t = useTranslate()
  const nameErrorId = useId()
  const nameInvalid = submitted && !name.trim()
  return (
    <>
      <ImeInput
        ref={nameRef}
        className={cn(
          BARE_HEADING_CLASS,
          'aria-invalid:px-2 aria-invalid:ring-1 aria-invalid:ring-destructive aria-invalid:outline-destructive'
        )}
        aria-label={t('bots.new.name', 'Name')}
        aria-invalid={nameInvalid || undefined}
        aria-describedby={nameInvalid ? nameErrorId : undefined}
        autoComplete="off"
        spellCheck={false}
        value={name}
        maxLength={BOT_NAME_MAX_LENGTH}
        placeholder={t('bots.new.name', 'Name')}
        onChange={(event) => setName(event.target.value)}
      />
      {nameInvalid ? (
        <p id={nameErrorId} role="alert" className={FIELD_ERROR}>
          {t('bots.new.validation.addName', 'Add a name')}
        </p>
      ) : null}
    </>
  )
}
