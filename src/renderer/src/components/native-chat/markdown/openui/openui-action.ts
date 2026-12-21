import { BuiltinActionType, type ActionEvent } from '@openuidev/react-lang'

export type OpenUiField = {
  name: string
  required?: boolean
  options?: readonly string[]
  checkbox?: boolean
}

export type OpenUiGesture = {
  form: string | null
  label: string
  fields: readonly OpenUiField[]
}

type Submission = { text: string } | { error: 'invalid' | 'tooLarge' }

function own(value: unknown, key: string): unknown {
  return value && typeof value === 'object' && Object.hasOwn(value, key)
    ? (value as Record<string, unknown>)[key]
    : undefined
}

/** The SDK may return its entire store for a button or a still-empty form. */
export function openUiSubmission(
  event: ActionEvent,
  gesture: OpenUiGesture,
  messageId: string,
  blockLine: number
): Submission | null {
  const { form, label, fields } = gesture
  if (
    event.type !== BuiltinActionType.ContinueConversation ||
    event.humanFriendlyMessage !== label ||
    (event.formName ?? null) !== form
  ) {
    return null
  }
  const values: Record<string, string | boolean> = Object.create(null)
  if (form !== null) {
    const state = own(event.formState, form)
    for (const { name, checkbox, required, options } of fields) {
      const field = own(state, name)
      const value = field === undefined ? (checkbox ? false : '') : own(field, 'value')
      if (checkbox) {
        if (typeof value !== 'boolean' || (required && !value)) {
          return { error: 'invalid' }
        }
      } else if (
        typeof value !== 'string' ||
        (required && !value.trim()) ||
        (value !== '' && options && !options.includes(value))
      ) {
        return { error: 'invalid' }
      }
      values[name] = value
    }
  }
  const text = `OpenUI ${JSON.stringify({ type: 'openui.submit', messageId, blockLine, form, label, values })}`
  return new TextEncoder().encode(text).length > 8192 ? { error: 'tooLarge' } : { text }
}

export type Receipt = 'sending' | 'submitted' | 'notSent' | 'unknown'

// Kept outside windowed rows and transcript remounts, never persisted or logged.
const receipts = new Map<string, Receipt>()
const listeners = new Set<() => void>()

export function subscribeOpenUiReceipts(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function openUiReceipt(key: string) {
  return receipts.get(key)
}

function record(key: string, status: Receipt) {
  receipts.set(key, status)
  listeners.forEach((listener) => listener())
}

export async function sendOpenUiOnce(
  key: string,
  text: string,
  send: (text: string) => Promise<boolean>
): Promise<void> {
  const previous = receipts.get(key)
  if (previous && previous !== 'notSent') {
    return
  }
  if (!previous && receipts.size >= 128) {
    for (const [oldest, receipt] of receipts) {
      if (receipt !== 'sending') {
        receipts.delete(oldest)
        break
      }
    }
    if (receipts.size >= 128) {
      return
    }
  }
  record(key, 'sending')
  let result: boolean
  try {
    result = await send(text)
  } catch {
    record(key, 'unknown')
    return
  }
  record(key, result === true ? 'submitted' : result === false ? 'notSent' : 'unknown')
}
