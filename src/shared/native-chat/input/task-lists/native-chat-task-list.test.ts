import { expect, it } from 'vitest'
import type { NativeChatMessage, NativeChatToolCallBlock } from '../../native-chat-types'
import { foldToolMessages } from '../../tools/native-chat-tool-fold'
import { formatAgentSessionHandoffState } from '../../transcript/agent-session-handoff-state'
import { diffNativeChatTaskLists, normalizeNativeChatTaskList } from './native-chat-task-list'
import { projectNativeChatTaskListFrames } from './native-chat-task-list-frames'
import {
  buildNativeChatTaskListRows,
  nativeChatTaskListPredecessors
} from './native-chat-task-list-history'
import { nativeChatDockedTaskList } from './native-chat-task-list-state'

const msg = (
  id: string,
  role: NativeChatMessage['role'],
  blocks: NativeChatMessage['blocks']
): NativeChatMessage => ({ id, role, source: 'transcript', timestamp: 1, blocks })

it('keeps the full OMP plan across messages and rejects partial updates', () => {
  const input = { op: 'done', task: 'Read' }
  const initial = { op: 'init', list: [{ items: ['Read'] }, { items: ['Edit'] }] }
  const first = msg('a', 'assistant', [{ type: 'tool-call', name: 'todo', input: initial }])
  const call: NativeChatToolCallBlock = { type: 'tool-call', name: 'todo', input, callId: 'b' }
  const output = 'Overall: 1/2 done, 1 open.\n  - [X] Read\n  - [ ] Edit (in progress)'
  const second = msg('b', 'assistant', [call, { type: 'tool-result', callId: 'b', output }])
  const history = nativeChatTaskListPredecessors([first, second])
  const row = buildNativeChatTaskListRows(second.blocks, history.get('b')).rows.get(call)!
  expect(diffNativeChatTaskLists(row.previous!, row.list).map((change) => change.kind)).toEqual([
    'completed',
    'started'
  ])
  expect(nativeChatDockedTaskList([first, second])?.tasks).toEqual([
    { content: 'Read', status: 'completed' },
    { content: 'Edit', status: 'in_progress' }
  ])
  expect(normalizeNativeChatTaskList('todo', input)).toBeNull()
  expect(normalizeNativeChatTaskList('todo', input, 'Overall: 1/2 done\n- [X] Read')).toBeNull()
})

function ompPlanAfterDone(output: string) {
  return [
    msg('init', 'assistant', [
      {
        type: 'tool-call',
        name: 'todo',
        input: { op: 'init', items: ['Read'] },
        state: 'completed'
      }
    ]),
    msg('done', 'assistant', [
      {
        type: 'tool-call',
        name: 'todo',
        input: { op: 'done', task: 'Read' },
        state: 'completed',
        callId: 'done'
      },
      { type: 'tool-result', callId: 'done', output }
    ]),
    msg('next', 'user', [{ type: 'text', text: 'Next turn' }])
  ]
}

it.each(['Remaining items: none.', '  Remaining items: none.\r\n'])(
  'clears a finished OMP plan from the dock and handoff on %j',
  (output) => {
    const messages = ompPlanAfterDone(output)
    expect.soft(nativeChatDockedTaskList(messages)).toBeNull()
    expect.soft(formatAgentSessionHandoffState({ goal: null, messages })).toBe('')
  }
)

it.each(['Remaining items: none', 'Remaining items: Read', 'Remaining items: none.txt'])(
  'keeps the last OMP plan in the dock and handoff on partial or nonempty output %j',
  (output) => {
    const messages = ompPlanAfterDone(output)
    expect(nativeChatDockedTaskList(messages)?.tasks).toEqual([
      { content: 'Read', status: 'pending' }
    ])
    expect(formatAgentSessionHandoffState({ goal: null, messages })).toContain(
      'Task list: [ ] Read'
    )
  }
)

function stepCall(
  id: string,
  input: unknown,
  state: NativeChatToolCallBlock['state'] = 'completed'
) {
  const call: NativeChatToolCallBlock = { type: 'tool-call', name: 'update_steps', input, state }
  return { call, msg: msg(id, 'assistant', [call]) }
}

const frameMsg = (id: string, kind: 'plan_update' | 'plan_removed', payload: unknown) =>
  msg(id, 'system', [
    {
      type: 'text',
      text: `antigravity · ${kind}`,
      providerFrame: {
        provider: 'antigravity',
        kind,
        payload: { head: JSON.stringify(payload), byteLength: 1, digest: 'd', truncated: false }
      }
    }
  ])

it('normalizes update_steps arrays/JSON strings and diffs skipped/failed statuses', () => {
  const s = (title: string, status: string) => ({ title, status })
  const t = (content: string, status: string) => ({ content, status })
  const raw = [
    s('A', 'done'),
    s('B', 'in_progress'),
    s('C', 'skipped'),
    s('D', 'failed'),
    s('E', 'pending')
  ]
  const tasks = [
    t('A', 'completed'),
    t('B', 'in_progress'),
    t('C', 'skipped'),
    t('D', 'failed'),
    t('E', 'pending')
  ]
  expect(normalizeNativeChatTaskList('update_steps', { steps: raw })).toEqual({ tasks })
  expect(normalizeNativeChatTaskList('update_steps', { steps: JSON.stringify(raw) })).toEqual({
    tasks
  })
  const prev = normalizeNativeChatTaskList('update_steps', {
    steps: [s('X', 'in_progress'), s('Y', 'pending')]
  })!
  const next = normalizeNativeChatTaskList('update_steps', {
    steps: [s('X', 'failed'), s('Y', 'skipped')]
  })!
  expect(diffNativeChatTaskLists(prev, next)).toEqual([
    { kind: 'failed', task: t('X', 'failed') },
    { kind: 'skipped', task: t('Y', 'skipped') }
  ])
})

it('projects historical ACP frames and isolates named plan dock & predecessor history', () => {
  const items = (id: string, planId: string, content: string, status: string) =>
    frameMsg(id, 'plan_update', {
      sessionUpdate: 'plan_update',
      plan: { type: 'items', planId, entries: [{ content, priority: 'high', status }] }
    })
  const msgs = projectNativeChatTaskListFrames(
    foldToolMessages([
      items('pa', 'a', 'Keep A', 'in_progress'),
      items('pb', 'b', 'Drop B', 'pending'),
      frameMsg('rb', 'plan_removed', { sessionUpdate: 'plan_removed', planId: 'b' })
    ])
  )
  const keepA = { planId: 'acp-plan:a', tasks: [{ content: 'Keep A', status: 'in_progress' }] }
  expect(nativeChatDockedTaskList(msgs)).toEqual(keepA)
  expect(nativeChatDockedTaskList([...msgs, stepCall('r', { steps: [] }, 'running').msg])).toEqual(
    keepA
  )
  const clearA = frameMsg('md', 'plan_update', {
    sessionUpdate: 'plan_update',
    plan: { type: 'markdown', planId: 'a', content: '# Plan' }
  })
  expect(nativeChatDockedTaskList([...msgs, clearA])).toBeNull()

  const p = (id: string, plan: string, status: string) =>
    stepCall(id, { planId: `acp-plan:${plan}`, steps: [{ title: `${plan}1`, status }] })
  const [a1, b1, a2, a3] = [
    p('a1', 'A', 'pending'),
    p('b1', 'B', 'pending'),
    p('a2', 'A', 'done'),
    p('a3', 'A', 'pending')
  ]
  const rmA = frameMsg('rm-a', 'plan_removed', { sessionUpdate: 'plan_removed', planId: 'A' })
  const history = nativeChatTaskListPredecessors([a1.msg, b1.msg, a2.msg, rmA, a3.msg])
  const prevOf = (x: typeof a1) =>
    buildNativeChatTaskListRows([x.call], history.get(x.msg.id)).rows.get(x.call)?.previous
  expect([prevOf(a1), prevOf(b1), prevOf(a2)?.tasks, prevOf(a3)]).toEqual([
    undefined,
    undefined,
    [{ content: 'A1', status: 'pending' }],
    undefined
  ])
})

it('docks a finished list until a later turn starts, and an unfinished one across turns', () => {
  const list = (status: string) => ({
    steps: [
      { title: 'A', status },
      { title: 'B', status }
    ]
  })
  const done = stepCall('done', list('done')).msg
  const user = (id: string, extra: Partial<NativeChatMessage> = {}) => ({
    ...msg(id, 'user', [{ type: 'text', text: id }]),
    ...extra
  })
  const opener = user('u1')
  const turn = [opener, done]
  const tasks = [
    { content: 'A', status: 'completed' },
    { content: 'B', status: 'completed' }
  ]
  expect(nativeChatDockedTaskList(turn)).toEqual({ tasks })
  for (const notANewTurn of [
    user('held', { steers: true }),
    user('queued', { queued: true }),
    user('unsent', { unsent: true }),
    user('echo', { deliveryState: 'unknown' })
  ]) {
    expect(nativeChatDockedTaskList([...turn, notANewTurn])).toEqual({ tasks })
  }
  const takenIn = [...turn, user('steer')]
  expect(nativeChatDockedTaskList(takenIn, ['u1', 'u1', 'u1'])).toEqual({ tasks })
  expect(nativeChatDockedTaskList(takenIn, ['u1', 'u1', 'steer'])).toBeNull()
  expect(nativeChatDockedTaskList([...turn, user('u2')])).toBeNull()
  const open = stepCall('open', list('in_progress')).msg
  expect(nativeChatDockedTaskList([opener, open, user('u2')])?.tasks).toHaveLength(2)
})
