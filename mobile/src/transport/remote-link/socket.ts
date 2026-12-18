import type {
  RemotePacket,
  RemoteStream
} from '../../../../src/shared/remote-runtime/remote-link/contract'
import type { RelayClientSocket } from '../../../../src/shared/remote-runtime/relay/client/relay-client-platform'

export type OpenStream = (signal: AbortSignal) => Promise<RemoteStream>

// A stream carries exactly one native RPC session. The normal framing layer still
// authenticates the pinned desktop key before it sends a credential or an RPC.
export class RemoteRpcSocket implements RelayClientSocket {
  readonly OPEN = 1
  readonly bufferedAmount = 0
  readyState = 0
  onopen: (() => void) | null = null
  onmessage: ((event: { data: unknown }) => void) | null = null
  onclose: ((event: { code: number }) => void) | null = null
  onerror: ((event: unknown) => void) | null = null
  private readonly controller = new AbortController()
  private stream: RemoteStream | null = null

  constructor(open: OpenStream) {
    void open(this.controller.signal).then(
      (stream) => {
        if (this.controller.signal.aborted) {
          stream.close()
          return
        }
        this.stream = stream
        stream.onData = (data) => {
          if (this.stream === stream) {
            this.onmessage?.({ data })
          }
        }
        stream.onClose = () => this.end(1006)
        this.readyState = this.OPEN
        this.onopen?.()
      },
      () => this.end(1006)
    )
  }

  send(data: RemotePacket): void {
    if (!this.stream) {
      throw new Error('Remote stream is closed')
    }
    this.stream.send(data)
  }

  close(): void {
    const stream = this.stream
    this.end(1000)
    stream?.close()
  }

  private end(code: number): void {
    if (this.readyState === 3) {
      return
    }
    this.readyState = 3
    this.stream = null
    this.controller.abort()
    this.onclose?.({ code })
  }
}
