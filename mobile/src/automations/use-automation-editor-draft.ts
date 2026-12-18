import { useEffect, useRef, useState } from 'react'
import type { MobileAutomation } from './automation-reply-schema'
import { automationDraftEdits, newAutomationDraft, type AutomationDraft } from './automation-draft'
import {
  type AutomationDraftPlace,
  discardAutomationEditorDraft,
  laySavedEdits,
  readAutomationEditorDraft,
  saveAutomationEditorDraft,
  watchAutomationEditorDraft
} from './automation-editor-draft-row'

/** Which part of the editor a detail row opens; none opens all of it. */
export type AutomationEditorSection = 'prompt' | 'where' | 'when'
export const SECTION_FIELDS: Record<AutomationEditorSection, readonly string[]> = {
  prompt: ['prompt'],
  where: ['setupId', 'workspaceMode', 'workspaceId', 'agentId', 'reuseSession'],
  when: ['rrule', 'timezone']
}

/** The editor's form, with the user's unsaved edits kept in a draft row and laid back over it on reopen. */
export function useAutomationEditorDraft(
  draftPlace: AutomationDraftPlace,
  current: MobileAutomation | undefined,
  initialDraft: AutomationDraft | undefined
) {
  const [saved] = useState(() => (initialDraft ? null : readAutomationEditorDraft(draftPlace)))
  const restored = useRef(saved)
  const [draft, setDraft] = useState(
    () => initialDraft ?? { ...newAutomationDraft(current), ...saved }
  )
  const original = useRef(newAutomationDraft(current))

  useEffect(() => {
    return watchAutomationEditorDraft(draftPlace, (edits) => {
      restored.current = edits
      setDraft((form) => laySavedEdits(form, original.current, edits))
    })
  }, [draftPlace])

  useEffect(() => {
    saveAutomationEditorDraft(draftPlace, automationDraftEdits(original.current, draft))
  }, [draft, draftPlace])

  return {
    draft,
    setDraft,
    original,
    // The form rebuilt from the host's values, with the saved edits on top.
    withSavedEdits: (form: AutomationDraft): AutomationDraft => ({ ...form, ...restored.current }),
    discard: () => discardAutomationEditorDraft(draftPlace)
  }
}
