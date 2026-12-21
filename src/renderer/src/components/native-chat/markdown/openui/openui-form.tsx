import {
  defineComponent,
  FormNameContext,
  useFormName,
  useGetFieldValue,
  useIsStreaming,
  useSetFieldValue,
  useStateField,
  useTriggerAction
} from '@openuidev/react-lang'
import { createContext, useContext, useId, useState } from 'react'
import { z } from 'zod/v4'
import { Button as UiButton } from '@/components/ui/button'
import { Input as UiInput } from '@/components/ui/input'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { useTranslate } from '@/i18n/use-translate'
import { useOpenUiAction } from './native-chat-openui-session'

export const MAX_FORM_FIELDS = 20

const nonBlank = z.string().refine((text) => text.trim().length > 0)
const name = nonBlank.refine((key) => key !== 'prototype' && !Object.hasOwn(Object.prototype, key))
const options = z
  .array(nonBlank)
  .min(1)
  .refine((items) => new Set(items).size === items.length)
const required = z.boolean().optional()
const simpleField = { name, label: nonBlank, required }
const optionField = { name, label: nonBlank, options, required }
const ShowErrors = createContext(false)

type FieldProps = {
  kind: 'Input' | 'Choice' | 'Select' | 'Checkbox'
  name: string
  label: string
  options?: string[]
  required?: boolean
}

function hasValue(value: unknown): boolean {
  return value === true || (typeof value === 'string' && value.trim() !== '')
}

function Field({ kind, name, label, options, required }: FieldProps) {
  const formName = useFormName()
  const { value } = useStateField(name)
  const setValue = useSetFieldValue()
  const streaming = useIsStreaming()
  const t = useTranslate()
  const id = useId()
  const showErrors = useContext(ShowErrors)
  const invalid = showErrors && required && !hasValue(value)
  const inputProps = {
    required,
    disabled: streaming,
    'aria-invalid': invalid || undefined,
    'aria-describedby': invalid ? `${id}-error` : undefined
  }
  const caption = (
    <>
      {label}
      {required && (
        <span aria-hidden="true" className="ml-1 text-destructive">
          *
        </span>
      )}
    </>
  )
  function update(next: string | boolean) {
    if (!streaming) {
      setValue(formName, kind, name, next, false)
    }
  }
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      {kind === 'Choice' ? (
        <>
          <div id={id} className="font-medium">
            {caption}
          </div>
          <RadioGroup
            {...inputProps}
            aria-labelledby={id}
            layout="inline"
            value={typeof value === 'string' ? value : ''}
            onValueChange={update}
          >
            {options?.map((option) => (
              <RadioGroupItem
                key={option}
                value={option}
                variant="pill"
                className="h-auto min-h-8 max-w-full whitespace-normal"
              >
                {option}
              </RadioGroupItem>
            ))}
          </RadioGroup>
        </>
      ) : kind === 'Checkbox' ? (
        <label className="flex items-center gap-2 font-medium">
          <input
            {...inputProps}
            type="checkbox"
            checked={value === true}
            className="size-4 shrink-0 accent-primary"
            onChange={(event) => update(event.currentTarget.checked)}
          />
          <span>{caption}</span>
        </label>
      ) : (
        <>
          <label htmlFor={id} className="font-medium">
            {caption}
          </label>
          {kind === 'Select' ? (
            <select
              {...inputProps}
              id={id}
              value={typeof value === 'string' ? value : ''}
              className="h-8 w-full min-w-0 rounded-md border border-border bg-input/30 px-2 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring aria-invalid:border-destructive disabled:opacity-50"
              onChange={(event) => update(event.currentTarget.value)}
            >
              <option value="">
                {t('components.settings.nativeChat.openUiSelectPlaceholder', 'Select an option')}
              </option>
              {options?.map((option) => (
                <option key={option} value={option}>
                  {option}
                </option>
              ))}
            </select>
          ) : (
            <UiInput
              {...inputProps}
              id={id}
              type="text"
              autoComplete="off"
              density="compact"
              className="h-8"
              value={typeof value === 'string' ? value : ''}
              onChange={(event) => update(event.currentTarget.value)}
            />
          )}
        </>
      )}
      {invalid && (
        <span role="alert" id={`${id}-error`} className="text-xs text-destructive">
          {t('components.settings.nativeChat.openUiRequired', 'This field is required.')}
        </span>
      )}
    </div>
  )
}

const Input = defineComponent({
  name: 'Input',
  description: 'One line of plain text.',
  props: z.strictObject(simpleField),
  component: ({ props }) => <Field {...props} kind="Input" />
})
const Select = defineComponent({
  name: 'Select',
  description: 'A dropdown of unique options.',
  props: z.strictObject(optionField),
  component: ({ props }) => <Field {...props} kind="Select" />
})
const Choice = defineComponent({
  name: 'Choice',
  description: 'Choose one of the visible options.',
  props: z.strictObject(optionField),
  component: ({ props }) => <Field {...props} kind="Choice" />
})
const Checkbox = defineComponent({
  name: 'Checkbox',
  description: 'A checkbox, unchecked by default.',
  props: z.strictObject(simpleField),
  component: ({ props }) => <Field {...props} kind="Checkbox" />
})

export const formFields = [Input, Select, Choice, Checkbox] as const
const actionClass =
  'h-auto min-h-8 max-w-full self-start whitespace-pre-wrap motion-safe:active:scale-[0.98]'

export const Form = defineComponent({
  name: 'Form',
  description: 'Collect named fields and submit them together to this chat.',
  props: z.strictObject({
    name,
    fields: z
      .array(z.union([Input.ref, Select.ref, Choice.ref, Checkbox.ref]))
      .max(MAX_FORM_FIELDS),
    submitLabel: nonBlank
  }),
  component: function FormView({ props, renderNode }) {
    const { name, fields, submitLabel } = props
    const triggerAction = useTriggerAction()
    const getValue = useGetFieldValue()
    const streaming = useIsStreaming()
    const { disabled, submit, feedback } = useOpenUiAction(name, submitLabel)
    const [showErrors, setShowErrors] = useState(false)
    const t = useTranslate()
    return (
      <form
        autoComplete="off"
        noValidate
        onSubmit={(event) => {
          event.preventDefault()
          event.stopPropagation()
          if (streaming || disabled || event.currentTarget.closest('fieldset:disabled, [inert]')) {
            return
          }
          if (fields.some(({ props }) => props.required && !hasValue(getValue(name, props.name)))) {
            setShowErrors(true)
            return
          }
          submit(
            () => triggerAction(submitLabel, name),
            fields.map(({ typeName, props }) => ({
              name: props.name,
              required: props.required,
              options: 'options' in props ? props.options : undefined,
              checkbox: typeName === 'Checkbox'
            }))
          )
        }}
      >
        <fieldset
          disabled={streaming || disabled}
          className="flex min-w-0 flex-col gap-3 rounded-lg border border-border/60 bg-card/40 p-3"
        >
          <FormNameContext.Provider value={name}>
            <ShowErrors.Provider value={showErrors}>{renderNode(fields)}</ShowErrors.Provider>
          </FormNameContext.Provider>
          <div className="text-xs leading-relaxed text-muted-foreground">
            {t(
              'components.settings.nativeChat.openUiFormNotice',
              'Submitting sends these fields to this chat. Do not enter passwords or other secrets.'
            )}
          </div>
          <UiButton
            type="submit"
            size="sm"
            className={actionClass}
            disabled={streaming || disabled}
          >
            {submitLabel}
          </UiButton>
        </fieldset>
        {feedback}
      </form>
    )
  }
})

export const Button = defineComponent({
  name: 'Button',
  description: 'Send only the visible button label to this chat.',
  props: z.strictObject({ label: nonBlank }),
  component: function ButtonView({ props: { label } }) {
    const triggerAction = useTriggerAction()
    const streaming = useIsStreaming()
    const { disabled, submit, feedback } = useOpenUiAction(null, label)
    const t = useTranslate()
    return (
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <UiButton
          type="button"
          size="sm"
          variant="outline"
          className={actionClass}
          disabled={streaming || disabled}
          onClick={() => submit(() => triggerAction(label))}
        >
          {label}
        </UiButton>
        <span className="text-xs text-muted-foreground">
          {t('components.settings.nativeChat.openUiSendToChat', 'Send to chat')}
        </span>
        {feedback}
      </div>
    )
  }
})
