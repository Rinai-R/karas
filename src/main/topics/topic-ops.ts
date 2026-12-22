import type { TopicStore } from './topic-store'

const operations = [
  'createTopic',
  'getTopic',
  'setItemUid',
  'setNotificationMode',
  'addMember',
  'getMember',
  'listMembers',
  'postEvent',
  'readEvents',
  'archiveTopic',
  'reserveItemCreation'
] as const satisfies readonly (keyof TopicStore)[]
const views = [
  'listTopics',
  'statusOf',
  'digestOf',
  'markAnnounced',
  'statusDeltas',
  'mentionedMembers'
] as const satisfies readonly (keyof TopicStore['views'])[]
const wakes = [
  'pendingWake',
  'prepareWake',
  'settleWake'
] as const satisfies readonly (keyof TopicStore['wakes'])[]
const progress = [
  'pending',
  'checkpoint',
  'acknowledge'
] as const satisfies readonly (keyof TopicStore['progress'])[]

type Remote<T, K extends keyof T> = {
  [P in K]: T[P] extends (...args: infer A) => infer R ? (...args: A) => Promise<R> : never
}

export type TopicRemote = Remote<TopicStore, (typeof operations)[number]> & {
  scope: object
  wakes: Remote<TopicStore['wakes'], (typeof wakes)[number]>
  views: Remote<TopicStore['views'], (typeof views)[number]>
  progress: Remote<TopicStore['progress'], (typeof progress)[number]>
}

export type TopicAccess = TopicStore | TopicRemote

export function remoteTopics(call: (op: string, args: unknown[]) => Promise<unknown>): TopicRemote {
  const methods = (ops: readonly string[]) =>
    Object.fromEntries(ops.map((op) => [op, (...args: unknown[]) => call(op, args)]))
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the same operation lists dispatch each request to the matching store, view or progress method.
  return {
    ...methods(operations),
    scope: {},
    views: methods(views),
    wakes: methods(wakes),
    progress: methods(progress)
  } as unknown as TopicRemote
}

function invoke<T, K extends keyof T>(
  target: T,
  keys: readonly K[],
  op: string,
  args: readonly unknown[]
) {
  const key = keys.find((name) => name === op)
  if (!key) {
    return undefined
  }
  const method = target[key]
  if (typeof method === 'function') {
    return { found: true, value: Reflect.apply(method, target, args) }
  }
  return undefined
}

export function callTopicOp(store: TopicStore, op: string, args: readonly unknown[]) {
  return (
    invoke(store, operations, op, args) ??
    invoke(store.views, views, op, args) ??
    invoke(store.wakes, wakes, op, args) ??
    invoke(store.progress, progress, op, args) ?? { found: false }
  )
}
