// @vitest-environment happy-dom

import type { RefObject } from 'react'
import { act, cleanup, renderHook } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { DictationSession } from './dictation-session-machine'
import {
  registerDictationTerminalTarget,
  type DictationInsertionTarget
} from './dictation-insertion-target'
import {
  createDictationKeptRecording,
  type DictationKeptRecording
} from './dictation-kept-recording'
import { terminalInsertConfirmation } from './dictation-terminal-confirm'
import { createDictationTranscriptDelivery } from './dictation-transcript-delivery'
import { useDictationQueuedSend } from './use-dictation-queued-send'

const writeClipboardText = vi.fn(async (_text: string) => {})

afterEach(() => {
  cleanup()
  document.body.replaceChildren()
  writeClipboardText.mockReset()
})

async function dictateThenEnter(terminalConfirmBeforeInsert: boolean, answer: boolean) {
  Object.defineProperty(window, 'api', {
    configurable: true,
    value: { ui: { writeClipboardText } }
  })
  const pane = document.createElement('div')
  pane.className = 'pane'
  pane.dataset.paneId = '7'
  const input = document.createElement('textarea')
  input.className = 'xterm-helper-textarea'
  pane.append(input)
  document.body.append(pane)
  const insert = vi.fn(async (_text: string, _paneId: number) => true)
  const pressEnter = vi.fn(async (_paneId: number) => {})
  const unregister = registerDictationTerminalTarget('tab', { insert, pressEnter })
  const target: DictationInsertionTarget = { kind: 'terminal', tabId: 'tab', paneId: 7, pane }
  const confirm = vi.fn(async (_options: { description?: string }) => answer)

  const deliver = createDictationTranscriptDelivery(
    false,
    terminalInsertConfirmation(target, { terminalConfirmBeforeInsert }, confirm)
  )
  const sessionRef: RefObject<DictationSession> = {
    current: { phase: 'listening', run: 1, sessionId: 'session', heardFinalText: true }
  }
  const keptRef: RefObject<DictationKeptRecording | null> = {
    current: createDictationKeptRecording(target, deliver, {})
  }
  const { result } = renderHook(() => useDictationQueuedSend(sessionRef, keptRef))

  deliver('git status', target)
  deliver('and git diff', target)
  act(() => expect(result.current.queueTerminalEnter(input)).toBe(true))
  deliver.releaseHeld()
  await act(() => result.current.release(1))
  unregister()
  return {
    insert,
    pressEnter,
    questions: confirm.mock.calls.map(([options]) => options.description)
  }
}

it('asks once with the whole transcript, then inserts into the original pane and sends Enter', async () => {
  const { insert, pressEnter, questions } = await dictateThenEnter(true, true)
  expect(questions).toEqual(['git status and git diff'])
  expect(insert.mock.calls).toEqual([['git status and git diff', 7]])
  expect(pressEnter).toHaveBeenCalledTimes(1)
})

it('copies the transcript to the clipboard and drops the queued Enter when the question is cancelled', async () => {
  const { insert, pressEnter } = await dictateThenEnter(true, false)
  expect(insert).not.toHaveBeenCalled()
  expect(pressEnter).not.toHaveBeenCalled()
  expect(writeClipboardText).toHaveBeenCalledWith('git status and git diff')
})

it('inserts without asking while the setting is off', async () => {
  const { insert, pressEnter, questions } = await dictateThenEnter(false, false)
  expect(questions).toEqual([])
  expect(insert).toHaveBeenCalledTimes(2)
  expect(pressEnter).toHaveBeenCalledTimes(1)
})
