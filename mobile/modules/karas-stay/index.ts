import { requireOptionalNativeModule } from 'expo'

export type Shown = {
  key: string
  title: string
  text: string
  computer: string
  url: string
  waits: boolean
  quiet: boolean
}

type Stay = {
  /** Keeps the app running in the background, and says so with `text`. */
  start(text: string): Promise<void>
  stop(): Promise<void>
  /** Sets the language of what Android itself shows of the app. Empty for the phone's. */
  speak(language: string): void
  /** Whether notifications are allowed. */
  isAllowed(): boolean
  notify(notice: Shown): void
  cancel(key: string): void
  clear(): void
  openSettings(): void
  /** Whether Android lets the app use the network while the phone sleeps. */
  isUnrestricted(): boolean
  askUnrestricted(): void
}

/** Only there on Android. */
export const stay = requireOptionalNativeModule<Stay>('KarasStay') ?? undefined
