export type BotHomeEventInput = {
  botId: string
  source: 'trigger' | 'automation' | 'setup' | 'topic' | 'mail' | 'worker'
  sourceKey: string
  messageId: string
  body: string
  operationId?: string
  version?: number
}

export type BotHomeEvent = Required<BotHomeEventInput> & {
  id: string
  digest: string
  state: 'pending' | 'writing' | 'awaiting_ack' | 'accepted' | 'settled' | 'cancelled'
  attempt: number
  generation: number | null
  incarnation: string | null
  /** The terminal that claimed it; null when a Chat did. */
  handle: string | null
  acceptedAt: number | null
  failures: number
}

export type AcceptedBotHomeEvent = BotHomeEvent & { acceptedAt: number }
export type BotHomeReceipt = Pick<BotHomeEvent, 'id' | 'operationId' | 'acceptedAt'>
export type InboxCaller = {
  botId: string
  generation: number
  incarnation: string
  handle: string | null
}
type Attempt = { id: string; attempt: number }
export type BotHomeCommand =
  | { kind: 'insert'; input: BotHomeEventInput }
  | { kind: 'due' }
  | { kind: 'head'; botId: string }
  | { kind: 'count'; botId: string }
  | { kind: 'delete'; botId: string }
  | { kind: 'wake'; botId: string }
  | { kind: 'pause'; botId: string }
  /** Records a pane or conversation as this Bot's Home. */
  | { kind: 'home'; botId: string; address: string }
  /** Whether mail will still wake this Home: a queued event, or a report not queued yet. */
  | { kind: 'coming'; botId: string }
  /** Ends the answered handoffs this Home read, and names those it left unanswered. */
  | { kind: 'turnEnded'; botId: string; retired: boolean }
  | { kind: 'cancel'; id: string }
  | { kind: 'status'; id: string }
  | { kind: 'acceptance'; botId: string; operationId: string }
  | ({ kind: 'claim'; caller: InboxCaller } & Attempt)
  | ({ kind: 'writing' } & Attempt)
  | ({ kind: 'retry'; delayMs: number; settling?: boolean } & Attempt)
  | ({ kind: 'written'; delayMs: number } & Attempt)
  | { kind: 'read'; caller: InboxCaller; id: string }
  | ({ kind: 'ack'; caller: InboxCaller; acceptedAt?: number; chatFingerprint?: string } & Attempt)
  | { kind: 'settle'; id: string }

export type BotHomeResults = {
  insert: BotHomeReceipt
  due: string[]
  head: BotHomeEvent | null
  count: number
  delete: void
  wake: void
  pause: void
  home: void
  coming: boolean
  turnEnded: string[]
  cancel: void
  status: Pick<BotHomeEvent, 'state' | 'acceptedAt'> | null
  acceptance: AcceptedBotHomeEvent | null
  claim: BotHomeEvent | null
  writing: boolean
  retry: void
  written: void
  read: BotHomeEvent | null
  ack: number | null
  settle: void
}
