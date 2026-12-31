import { useSyncExternalStore } from 'react'
import { keep, load } from './disk'

export type Appearance = 'system' | 'dark' | 'light'
/** Empty for the phone's language. */
export type Language = '' | 'zh' | 'en'
/** What the phone tells of while the app isn't open: also what is done, only what waits for the
 * user, or nothing. */
export type Notify = 'all' | 'asks' | 'none'
export type TextSize = 'small' | 'normal' | 'large'

type Settings = {
  appearance: Appearance
  language: Language
  /** Groups on the home page that are folded, and bots whose sessions are shown, by their ids. */
  folded: string[]
  opened: string[]
  notify: Notify
  /** Bots for which it is different, by their ids. */
  notifyBots: Record<string, Notify>
  textSize: TextSize
  /** Steps are listed one by one, not summed up in a line. */
  steps: boolean
  /** What is dictated in, such as `en-US`. Empty for the phone's language. */
  speech: string
  /** The app looks for a new version by itself. */
  updates: boolean
}

let settings: Settings = {
  appearance: 'system',
  language: '',
  folded: [],
  opened: [],
  notify: 'none',
  notifyBots: {},
  textSize: 'normal',
  steps: false,
  speech: '',
  updates: true,
  ...load<Settings>('settings')
}
const listeners = new Set<() => void>()

export const getSettings = (): Settings => settings

export function onSettings(on: () => void): () => void {
  listeners.add(on)
  return () => listeners.delete(on)
}

export function setSettings(change: Partial<Settings>): void {
  settings = { ...settings, ...change }
  keep('settings', settings)
  listeners.forEach((listen) => listen())
}

export function useSettings(): Settings {
  return useSyncExternalStore(onSettings, getSettings)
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
