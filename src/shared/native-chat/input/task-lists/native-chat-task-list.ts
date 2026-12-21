export type NativeChatTaskStatus = 'pending' | 'in_progress' | 'completed' | 'skipped' | 'failed'
export type NativeChatTask = {
  content: string
  status: NativeChatTaskStatus
  activeForm?: string
}
export type NativeChatTaskList = {
  tasks: NativeChatTask[]
  explanation?: string
  planId?: string
}
export type NativeChatTaskChange = {
  kind: 'added' | 'removed' | 'started' | 'completed' | 'skipped' | 'failed' | 'pending' | 'updated'
  task: NativeChatTask
}
export type NativeChatTaskListTool = 'todowrite' | 'update_plan'

type TaskListFormat =
  | { tool: 'todowrite'; entries: 'todos'; label: 'content' }
  | { tool: 'todowrite'; entries: 'omp_todo'; label: 'content' }
  | { tool: 'update_plan'; entries: 'plan'; label: 'step' }
  | { tool: 'update_plan'; entries: 'steps'; label: 'title' }

const TASK_LIST_FORMATS = new Map<string, TaskListFormat>([
  ['todowrite', { tool: 'todowrite', entries: 'todos', label: 'content' }],
  ['todo', { tool: 'todowrite', entries: 'omp_todo', label: 'content' }],
  ['update_plan', { tool: 'update_plan', entries: 'plan', label: 'step' }],
  ['update_steps', { tool: 'update_plan', entries: 'steps', label: 'title' }]
])

const taskListFormat = (name: string): TaskListFormat | null =>
  TASK_LIST_FORMATS.get(name.trim().toLowerCase()) ?? null

export function nativeChatTaskListTool(name: string): NativeChatTaskListTool | null {
  return taskListFormat(name)?.tool ?? null
}

function record(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null
}

function nonemptyString(value: unknown): string | undefined {
  return typeof value === 'string' && value.trim() ? value.trim() : undefined
}

function parseTaskStatus(status: unknown, format: TaskListFormat): NativeChatTaskStatus {
  if (status === 'in_progress' || (format.tool === 'update_plan' && status === 'inProgress')) {
    return 'in_progress'
  }
  if (status === 'completed' || (format.entries === 'steps' && status === 'done')) {
    return 'completed'
  }
  if (format.entries === 'steps' && (status === 'skipped' || status === 'failed')) {
    return status
  }
  return 'pending'
}

/** Parse OMP `todo` tool's full checklist from its result output (`- [X] ...`, `- [ ] ... (in progress)`). */
function parseOmpTodoOutput(output: string | undefined): NativeChatTaskList | null {
  if (!output) {
    return null
  }
  if (output.trim() === 'Remaining items: none.') {
    return { tasks: [] }
  }
  const tasks: NativeChatTask[] = []
  for (const rawLine of output.split('\n')) {
    const match = /^\s*-\s+\[([ Xx~-])\]\s+(.+?)\s*$/.exec(rawLine)
    if (!match) {
      continue
    }
    const marker = match[1]
    let content = match[2]!.trim()
    let status: NativeChatTaskStatus = 'pending'
    if (marker === 'X' || marker === 'x') {
      status = 'completed'
    } else if (marker === '~' || marker === '-') {
      status = 'skipped'
    } else if (content.endsWith('(in progress)')) {
      status = 'in_progress'
      content = content.slice(0, -'(in progress)'.length).trim()
    }
    if (content) {
      tasks.push({ content, status })
    }
  }
  // A bounded preview can end mid-list. Treating it as a snapshot invents removals.
  const total = /^Overall: \d+\/(\d+) done/m.exec(output)?.[1]
  if (total !== undefined && tasks.length !== Number(total)) {
    return null
  }
  return tasks.length || total === '0' ? { tasks } : null
}

export function normalizeNativeChatTaskList(
  name: string,
  input: unknown,
  output?: string
): NativeChatTaskList | null {
  const format = taskListFormat(name)
  if (!format) {
    return null
  }
  if (format.entries === 'omp_todo') {
    const snapshot = parseOmpTodoOutput(output)
    if (snapshot) {
      return snapshot
    }
  }
  if (typeof input === 'string') {
    try {
      input = JSON.parse(input)
    } catch {
      return null
    }
  }
  const value = record(input)
  if (format.entries === 'omp_todo') {
    // Only init carries the whole plan. A done/start/append input is a delta.
    if (value?.op !== 'init') {
      return null
    }
    const tasks: NativeChatTask[] = []
    for (const phase of Array.isArray(value.list) ? value.list : [value]) {
      const items = record(phase)?.items
      if (Array.isArray(items)) {
        for (const item of items) {
          const content = nonemptyString(item)
          if (content) {
            tasks.push({ content, status: 'pending' })
          }
        }
      }
    }
    return tasks.length ? { tasks } : null
  }
  let entries: unknown = value?.[format.entries]
  // Antigravity transcripts can store `steps` as JSON-encoded text.
  if (format.entries === 'steps' && typeof entries === 'string') {
    try {
      entries = JSON.parse(entries)
    } catch {
      return null
    }
  }
  if (!Array.isArray(entries)) {
    return null
  }
  const tasks: NativeChatTask[] = []
  for (const entry of entries) {
    const item = record(entry)
    const content = nonemptyString(item?.[format.label])
    if (!item || !content) {
      continue
    }
    const status = parseTaskStatus(item.status, format)
    const activeForm = format.tool === 'todowrite' ? nonemptyString(item.activeForm) : undefined
    tasks.push({ content, status, ...(activeForm ? { activeForm } : {}) })
  }
  if (entries.length > 0 && tasks.length === 0) {
    return null
  }
  const explanation = format.tool === 'update_plan' ? nonemptyString(value?.explanation) : undefined
  const planId = format.entries === 'steps' ? nonemptyString(value?.planId) : undefined
  return {
    tasks,
    ...(explanation ? { explanation } : {}),
    ...(planId ? { planId } : {})
  }
}

/** Shared task copy for desktop translations and direct mobile rendering. */
export const NATIVE_CHAT_TASK_LIST_COPY = {
  title: 'Tasks',
  completed: 'Completed',
  inProgress: 'In progress',
  pending: 'Pending',
  skipped: 'Skipped',
  failed: 'Failed',
  empty: 'No tasks',
  progress: '{{completed}} of {{total}} tasks completed',
  added: 'Added {{task}}',
  removed: 'Removed {{task}}',
  started: 'Started {{task}}',
  finished: 'Completed {{task}}',
  skippedTask: 'Skipped {{task}}',
  failedTask: 'Failed {{task}}',
  reset: 'Marked pending: {{task}}',
  updated: 'Updated {{task}}',
  unchanged: 'Tasks unchanged',
  showAll: 'Full task list'
} as const

export type NativeChatTaskChangeCopyKey =
  | 'added'
  | 'removed'
  | 'started'
  | 'finished'
  | 'skippedTask'
  | 'failedTask'
  | 'reset'
  | 'updated'

/** Which sentence a change reads as, and the task it names. */
export function nativeChatTaskChangeWords(change: NativeChatTaskChange): {
  key: NativeChatTaskChangeCopyKey
  task: string
} {
  switch (change.kind) {
    case 'added':
    case 'removed':
    case 'started':
      return { key: change.kind, task: change.task.content }
    case 'completed':
      return { key: 'finished', task: change.task.content }
    case 'skipped':
      return { key: 'skippedTask', task: change.task.content }
    case 'failed':
      return { key: 'failedTask', task: change.task.content }
    case 'pending':
      return { key: 'reset', task: change.task.content }
    case 'updated':
      return { key: 'updated', task: nativeChatTaskLabel(change.task) }
  }
}

export function nativeChatCompletedTaskCount(list: NativeChatTaskList): number {
  return list.tasks.filter((task) => task.status === 'completed').length
}

export function nativeChatTaskLabel(task: NativeChatTask): string {
  return task.status === 'in_progress' && task.activeForm ? task.activeForm : task.content
}

const STATUS_CHANGE_KIND: Record<NativeChatTaskStatus, NativeChatTaskChange['kind']> = {
  completed: 'completed',
  in_progress: 'started',
  skipped: 'skipped',
  failed: 'failed',
  pending: 'pending'
}

/** Content plus occurrence is the only identity the providers give these entries. */
export function diffNativeChatTaskLists(
  previous: NativeChatTaskList,
  current: NativeChatTaskList
): NativeChatTaskChange[] {
  const byContent = new Map<string, NativeChatTask[]>()
  for (const task of previous.tasks) {
    const matches = byContent.get(task.content)
    if (matches) {
      matches.push(task)
    } else {
      byContent.set(task.content, [task])
    }
  }
  const occurrences = new Map<string, number>()
  const consumed = new Set<NativeChatTask>()
  const changes: NativeChatTaskChange[] = []
  for (const task of current.tasks) {
    const occurrence = occurrences.get(task.content) ?? 0
    occurrences.set(task.content, occurrence + 1)
    const before = byContent.get(task.content)?.[occurrence]
    if (!before) {
      changes.push({ kind: 'added', task })
      continue
    }
    consumed.add(before)
    if (before.status !== task.status) {
      changes.push({ kind: STATUS_CHANGE_KIND[task.status], task })
    } else if (before.activeForm !== task.activeForm) {
      changes.push({ kind: 'updated', task })
    }
  }
  for (const task of previous.tasks) {
    if (!consumed.has(task)) {
      changes.push({ kind: 'removed', task })
    }
  }
  return changes
}
