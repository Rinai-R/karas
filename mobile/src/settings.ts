import { useSyncExternalStore } from 'react'
import { keep, load } from './disk'

export type Appearance = 'system' | 'dark' | 'light'

type Settings = {
  appearance: Appearance
  /** Groups on the home page that are folded, and bots whose sessions are shown, by their ids. */
  folded: string[]
  opened: string[]
}

let settings: Settings = { appearance: 'system', folded: [], opened: [], ...load<Settings>('settings') }
const listeners = new Set<() => void>()

export function setSettings(change: Partial<Settings>): void {
  settings = { ...settings, ...change }
  keep('settings', settings)
  listeners.forEach((listen) => listen())
}

export function useSettings(): Settings {
  return useSyncExternalStore(
    (on) => {
      listeners.add(on)
      return () => listeners.delete(on)
    },
    () => settings
  )
}

export const toggled = (list: string[], id: string): string[] =>
  list.includes(id) ? list.filter((other) => other !== id) : [...list, id]

/** What was written and not sent, by conversation. */
const drafts = new Map(Object.entries(load<Record<string, string>>('drafts') ?? {}))
let saving: ReturnType<typeof setTimeout> | undefined

export const draftOf = (key: string): string => drafts.get(key) ?? ''

export function setDraft(key: string, text: string): void {
  if (text) {
    drafts.set(key, text)
  } else {
    drafts.delete(key)
  }
  clearTimeout(saving)
  saving = setTimeout(() => keep('drafts', Object.fromEntries(drafts)), 400)
}
