// Pi RPC stub for the chat tool-flow golden. "run tool flow check": four fast tool calls paced like a
// real agent (each settles 60ms after it starts), then a fifth held open by a confirm dialog so the
// turn stays live. "send malformed call": one tool call whose path is not a string.
// "Compare the samples": a Python result echoing the call and a JavaScript result with output only.
const fs = require('node:fs')
const path = require('node:path')
const readline = require('node:readline')

const [sessionDir, ...args] = process.argv.slice(2)
if (args.includes('--version') || args.includes('-v')) {
  process.stdout.write('1.8.0\n')
  process.exit(0)
}
const idx = args.indexOf('--session')
const sessionFile =
  idx !== -1 && args[idx + 1]
    ? args[idx + 1]
    : path.join(sessionDir, `pi-flow-${process.pid}.jsonl`)
fs.mkdirSync(path.dirname(sessionFile), { recursive: true })
if (!fs.existsSync(sessionFile)) {
  const hdr = { type: 'session', version: 3, id: `pi-flow-${process.pid}`, cwd: process.cwd() }
  fs.writeFileSync(sessionFile, `${JSON.stringify(hdr)}\n`)
}
const write = (frame) => process.stdout.write(`${JSON.stringify(frame)}\n`)
const model = { provider: 'openai', id: 'gpt-6', name: 'GPT-6', reasoning: false }
let isStreaming = false
let msgTs = 0
const reply = (req, data) => {
  const id = req.id ? { id: req.id } : {}
  write({ ...id, type: 'response', command: req.type, success: true, data })
}
const msg = (text) => ({
  role: 'assistant',
  content: text ? [{ type: 'text', text }] : [],
  timestamp: msgTs
})
const upd = (e, text) =>
  write({ type: 'message_update', assistantMessageEvent: e, message: msg(text) })
const text = (r) => ({ content: [{ type: 'text', text: r }] })
const at = (ms, fn) => setTimeout(fn, ms)

const FAST_TOOLS = [
  ['flow-read-1', 'read', { path: 'notes.md' }, text('line one\nline two')],
  ['flow-write-1', 'write', { path: 'scratch.md', content: 'a\nb\n' }, text('Wrote scratch.md')],
  [
    'flow-edit-1',
    'edit',
    { path: 'scratch.md', oldText: 'a', newText: 'c' },
    { details: { patch: '@@ -1 +1 @@\n-a\n+c' } }
  ],
  ['flow-bash-1', 'bash', { command: 'wc -l scratch.md' }, text('2 scratch.md')]
]
const STEP_MS = 350
const FAST_MS = 60
const HELD = ['flow-bash-2', 'bash', { command: 'rm scratch.md' }]

function endTurn(full) {
  upd({ type: 'text_delta', contentIndex: 0, delta: full }, full)
  upd({ type: 'text_end', contentIndex: 0, content: full }, full)
  write({ type: 'message_end', message: msg(full) })
  isStreaming = false
  write({ type: 'agent_end' })
  write({ type: 'agent_settled' })
}

function runToolFlow() {
  FAST_TOOLS.forEach(([toolCallId, toolName, toolArgs, result], i) => {
    const start = (i + 1) * STEP_MS
    at(start, () => write({ type: 'tool_execution_start', toolCallId, toolName, args: toolArgs }))
    at(start + FAST_MS, () =>
      write({ type: 'tool_execution_end', toolCallId, toolName, result, isError: false })
    )
  })
  at((FAST_TOOLS.length + 1) * STEP_MS, () => {
    write({ type: 'tool_execution_start', toolCallId: HELD[0], toolName: HELD[1], args: HELD[2] })
    const dlg = { id: 'dlg-flow-1', method: 'confirm', title: 'Remove scratch file?' }
    write({ type: 'extension_ui_request', ...dlg, message: 'Confirm cleanup' })
  })
}

function runSamples() {
  const python = {
    language: 'py',
    title: 'Summarize response times',
    code: 'from statistics import median\n\ntimes = [18, 24, 31]\nprint(f"Median: {median(times)} ms")'
  }
  const javascript = {
    language: 'js',
    title: 'Count fast responses',
    code: 'const times = [18, 24, 31]\nconst fast = times.filter(ms => ms < 30)\nconsole.log(`${fast.length} fast responses`)'
  }
  const samples = [
    [python, `[py] ${python.title}\n${python.code}\n[backgrounded as samples-1]`],
    [javascript, '2 fast responses']
  ]
  for (const [args, output] of samples) {
    const call = { toolCallId: `flow-${args.language}`, toolName: 'eval' }
    write({ type: 'tool_execution_start', ...call, args })
    write({ type: 'tool_execution_end', ...call, result: text(output), isError: false })
  }
  endTurn('Two of the three responses took less than 30 ms.')
}

function runMalformedCall() {
  const call = { toolCallId: 'flow-bad-1', toolName: 'edit' }
  write({ type: 'tool_execution_start', ...call, args: { path: { nested: true }, oldText: 1 } })
  write({ type: 'tool_execution_end', ...call, result: { details: { patch: 42 } }, isError: false })
  endTurn('Malformed call sent.')
}

readline.createInterface({ input: process.stdin, crlfDelay: Infinity }).on('line', (line) => {
  let req
  try {
    req = JSON.parse(line)
  } catch {
    return
  }
  const st = { sessionFile, model, thinkingLevel: 'medium', isStreaming, isCompacting: false }
  const simple = {
    get_state: { ...st, pendingMessageCount: 0 },
    get_available_models: { models: [model] },
    get_commands: { commands: [] },
    get_session_stats: { tokens: { input: 10, output: 20, total: 30 } }
  }
  if (req.type in simple) {
    reply(req, simple[req.type])
  } else if (req.type === 'prompt') {
    isStreaming = true
    msgTs = Date.now()
    reply(req, {})
    write({ type: 'agent_start' })
    write({ type: 'message_start', message: msg('') })
    if (String(req.message ?? '').includes('malformed')) {
      runMalformedCall()
    } else if (String(req.message ?? '').includes('Compare the samples')) {
      runSamples()
    } else {
      runToolFlow()
    }
  } else if (req.type === 'extension_ui_response') {
    if (isStreaming && req.id === 'dlg-flow-1') {
      const end = {
        toolCallId: HELD[0],
        toolName: HELD[1],
        result: text('removed'),
        isError: false
      }
      write({ type: 'tool_execution_end', ...end })
      endTurn('Tool flow round done.')
    }
  } else {
    reply(req, {})
  }
})
