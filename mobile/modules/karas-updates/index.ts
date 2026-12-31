import { requireOptionalNativeModule, type NativeModule } from 'expo'

/** What goes wrong has one of these as its `code`. Anything else is the connection.
 * - `BUSY`: GitHub was asked too often
 * - `ROOM`: there is no room for it on the phone
 * - `WRONG`: it isn't the file that was released
 * - `FOREIGN`: it is another app, or signed by somebody else
 * - `VERSION`: it is another version */
export type Code = 'BUSY' | 'ROOM' | 'WRONG' | 'FOREIGN' | 'VERSION'

declare class Updates extends NativeModule<{ progress(event: { run: number; got: number }): void }> {
  /** What is at an address. Like `fetch`, only over https, also after a redirect. */
  ask(url: string): Promise<string>
  /** Downloads an APK and checks it. Gives its path. */
  fetch(run: number, url: string, size: number, sha256: string, version: string): Promise<string>
  /** Ends every download but that of `run`, and deletes what is there. */
  clear(run: number): void
  /** Whether Android lets the app install others. */
  isAllowed(): boolean
  askAllowed(): void
  /** Opens Android's installer. */
  install(path: string): void
}

/** Only there on Android. */
export const updates = requireOptionalNativeModule<Updates>('KarasUpdates') ?? undefined
