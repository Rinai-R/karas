// Pi RPC stub for the chat tool-flow golden: four settled tool calls, then a fifth held open by a
// confirm dialog so the turn stays live until the test answers it.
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

const SETTLED_TOOLS = [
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
const HELD = ['flow-bash-2', 'bash', { command: 'rm scratch.md' }]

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
    for (const [toolCallId, toolName, toolArgs, result] of SETTLED_TOOLS) {
      write({ type: 'tool_execution_start', toolCallId, toolName, args: toolArgs })
      write({ type: 'tool_execution_end', toolCallId, toolName, result, isError: false })
    }
    write({ type: 'tool_execution_start', toolCallId: HELD[0], toolName: HELD[1], args: HELD[2] })
    const dlg = { id: 'dlg-flow-1', method: 'confirm', title: 'Remove scratch file?' }
    write({ type: 'extension_ui_request', ...dlg, message: 'Confirm cleanup' })
  } else if (req.type === 'extension_ui_response') {
    if (isStreaming && req.id === 'dlg-flow-1') {
      const end = {
        toolCallId: HELD[0],
        toolName: HELD[1],
        result: text('removed'),
        isError: false
      }
      write({ type: 'tool_execution_end', ...end })
      const full = 'Tool flow round done.'
      upd({ type: 'text_delta', contentIndex: 0, delta: full }, full)
      upd({ type: 'text_end', contentIndex: 0, content: full }, full)
      write({ type: 'message_end', message: msg(full) })
      isStreaming = false
      write({ type: 'agent_end' })
      write({ type: 'agent_settled' })
    }
  } else {
    reply(req, {})
  }
})
