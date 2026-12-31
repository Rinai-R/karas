import { requireNativeModule, type NativeModule } from 'expo'

/** Ports of the phone's own 127.0.0.1. Any app on the phone can connect to them. */
export declare class Ports extends NativeModule<{
  connection(event: { port: number; id: number }): void
}> {
  /** Listens on this port, or on another one if it isn't free. Gives the one it is. */
  listen(port: number): Promise<number>
  unlisten(port: number): void
  /** What the other end says next, or nothing once it is done. */
  read(id: number): Promise<Uint8Array | null>
  /** Inflates what follows what was written before, and says it. Done once the other end took it, and
   * not to be called again until then. */
  write(id: number, deflated: Uint8Array): Promise<void>
  close(id: number): void
}

export const ports = requireNativeModule<Ports>('KarasPorts')
