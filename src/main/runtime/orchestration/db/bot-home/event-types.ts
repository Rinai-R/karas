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
  acceptedAt: number | null
  failures: number
}

export type AcceptedBotHomeEvent = BotHomeEvent & { acceptedAt: number }
export type BotHomeReceipt = Pick<BotHomeEvent, 'id' | 'operationId' | 'acceptedAt'>
export type InboxCaller = { botId: string; generation: number; incarnation: string }
type Attempt = { id: string; attempt: number }
export type BotHomeCommand =
  | { kind: 'insert'; input: BotHomeEventInput }
  | { kind: 'due' }
  | { kind: 'head'; botId: string }
  | { kind: 'count'; botId: string }
  | { kind: 'delete'; botId: string }
  | { kind: 'wake'; botId: string }
  | { kind: 'pause'; botId: string }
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
