import { BuiltinActionType, type ActionEvent } from '@openuidev/react-lang'
import { expect, it, vi } from 'vitest'
import {
  openUiReceipt,
  openUiSubmission,
  sendOpenUiOnce,
  type OpenUiGesture
} from './openui-action'

const gesture: OpenUiGesture = {
  form: 'plan',
  label: 'Choose',
  fields: [
    { name: 'tier', options: ['A', 'B'], required: true },
    { name: 'confirm', checkbox: true },
    { name: 'notes' }
  ]
}
const event: ActionEvent = {
  type: BuiltinActionType.ContinueConversation,
  humanFriendlyMessage: 'Choose',
  params: { url: 'hidden' },
  formName: 'plan',
  formState: {
    plan: { tier: { value: 'A' }, hidden: { value: 'private' } },
    other: { tier: { value: 'B' } }
  }
}

it('includes only the fields of the submitted form and leaves independent buttons empty', () => {
  const identity = { type: 'openui.submit', messageId: 'reply', blockLine: 4, label: 'Choose' }
  const form = openUiSubmission(event, gesture, 'reply', 4)
  const button = openUiSubmission(
    { ...event, formName: undefined },
    { ...gesture, form: null, fields: [] },
    'reply',
    4
  )
  expect(form && 'text' in form && JSON.parse(form.text.slice('OpenUI '.length))).toEqual({
    ...identity,
    form: 'plan',
    values: { tier: 'A', confirm: false, notes: '' }
  })
  expect(button && 'text' in button && JSON.parse(button.text.slice('OpenUI '.length))).toEqual({
    ...identity,
    form: null,
    values: {}
  })
})

it('rejects mismatched events, invalid fields and oversized UTF-8 submissions', () => {
  for (const change of [
    { formName: 'other' },
    { humanFriendlyMessage: 'Changed' },
    { type: 'OpenUrl' }
  ]) {
    expect(openUiSubmission({ ...event, ...change }, gesture, 'm', 1)).toBeNull()
  }
  for (const value of [undefined, '  ', 'C', true]) {
    const formState = { plan: { tier: { value } } }
    expect(openUiSubmission({ ...event, formState }, gesture, 'm', 1)).toEqual({ error: 'invalid' })
  }
  const formState = { plan: { tier: { value: 'A' }, notes: { value: '字'.repeat(2800) } } }
  expect(openUiSubmission({ ...event, formState }, gesture, 'm', 1)).toEqual({ error: 'tooLarge' })
})

it('requires nonblank free text even without a choice list', () => {
  const required = { ...gesture, fields: [{ name: 'notes', required: true }] }
  for (const value of ['', ' \t\n ', 'Send details']) {
    const formState = { plan: { notes: { value } } }
    const result = openUiSubmission({ ...event, formState }, required, 'm', 1)
    if (value === 'Send details') {
      expect(result).toMatchObject({ text: expect.stringContaining('Send details') })
    } else {
      expect(result).toEqual({ error: 'invalid' })
    }
  }
})

it('locks synchronously and allows a manual retry only on explicit rejection', async () => {
  const pending = Promise.withResolvers<boolean>()
  const send = vi.fn().mockReturnValueOnce(pending.promise).mockResolvedValueOnce(true)
  const first = sendOpenUiOnce('retry', 'text', send)
  expect(openUiReceipt('retry')).toBe('sending')
  await sendOpenUiOnce('retry', 'text', send)
  expect(send).toHaveBeenCalledTimes(1)
  pending.resolve(false)
  await first
  expect(openUiReceipt('retry')).toBe('notSent')
  await sendOpenUiOnce('retry', 'text', send)
  await sendOpenUiOnce('retry', 'text', send)
  expect(send).toHaveBeenCalledTimes(2)
  expect(openUiReceipt('retry')).toBe('submitted')
  send.mockRejectedValueOnce(new Error('connection lost'))
  await sendOpenUiOnce('uncertain', 'text', send)
  await sendOpenUiOnce('uncertain', 'text', send)
  expect(send).toHaveBeenCalledTimes(3)
  expect(openUiReceipt('uncertain')).toBe('unknown')
})
