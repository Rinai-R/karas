// Replay the same report as plain code and as a streamed card, with no provider account.
const fs = require('node:fs')
const path = require('node:path')
const readline = require('node:readline')

const [dir, ...args] = process.argv.slice(2)
if (args.includes('--version') || args.includes('-v')) {
  process.stdout.write('1.8.0\n')
  process.exit(0)
}
const idx = args.indexOf('--session')
const sessionFile = idx === -1 ? path.join(dir, `pi-${process.pid}.jsonl`) : args[idx + 1]
fs.mkdirSync(path.dirname(sessionFile), { recursive: true })
if (!fs.existsSync(sessionFile)) {
  const header = { type: 'session', version: 3, id: `pi-${process.pid}`, cwd: process.cwd() }
  fs.writeFileSync(sessionFile, `${JSON.stringify(header)}\n`)
}
const scratch = process.env.KARAS_CHAT_SCRATCH_DIR
const skills = args.filter((_, index) => args[index - 1] === '--skill')
const openUiSkill = skills.some((root) =>
  fs.existsSync(path.join(root, 'karas-openui', 'SKILL.md'))
)
const report = [
  '```openui',
  'root = Card("Weekly delivery", [metrics, charts, teams, send])',
  'metrics = Grid(2, [done, lead])',
  'done = KPI("Completed", "42", "+6")',
  'lead = KPI("On time", "93%", "+3 pts")',
  'charts = Grid(2, [trend, queue])',
  'trend = LineChart("Completed by day", ["Mon", "Tue", "Wed", "Thu", "Fri"], [6, 9, 7, 12, 8])',
  'queue = BarChart("Open by team", ["Core", "Web", "Apps"], [3, 7, 5])',
  'teams = Table(["Team", "Completed", "Open"], [["Core", 18, 3], ["Web", 14, 7], ["Apps", 10, 5]])',
  'send = Button("Send report")'
].join('\n')
const model = { provider: 'openai', id: 'gpt-6', name: 'GPT-6', reasoning: false }
const write = (frame) => process.stdout.write(`${JSON.stringify(frame)}\n`)
let isStreaming = false
let timestamp = 0
let text = ''
const message = () => ({
  role: 'assistant',
  timestamp,
  content: text ? [{ type: 'text', text }] : []
})
const update = (assistantMessageEvent) =>
  write({ type: 'message_update', assistantMessageEvent, message: message() })

function append(delta) {
  text += delta
  update({ type: 'text_delta', contentIndex: 0, delta })
}

function finish(delta) {
  append(delta)
  update({ type: 'text_end', contentIndex: 0, content: text })
  write({ type: 'message_end', message: message() })
  isStreaming = false
  write({ type: 'agent_end' })
  write({ type: 'agent_settled' })
}

function streamReport() {
  if (!scratch) {
    finish('The HTML scratch directory is missing.')
    return
  }
  fs.writeFileSync(
    path.join(scratch, 'capacity.html'),
    '<!doctype html><html><body style="margin:0;font:14px var(--font-sans, sans-serif);color:var(--foreground)">' +
      '<strong>Team capacity</strong> &nbsp; 42 of 48 slots filled' +
      '<div style="margin-top:8px;background:var(--muted);border-radius:6px;overflow:hidden">' +
      '<div style="height:8px;width:87.5%;background:var(--chart-2)"></div></div></body></html>'
  )
  // Hold the closing fence until Playwright has inspected the in-progress reply.
  const release = path.join(dir, 'finish-report')
  fs.watchFile(release, { interval: 50, persistent: false }, (stat) => {
    if (stat.nlink) {
      fs.unwatchFile(release)
      finish('```\n\n::karas-visual{file="capacity.html" title="Team capacity"}')
    }
  })
  append(`${report}\n`)
}

readline.createInterface({ input: process.stdin, crlfDelay: Infinity }).on('line', (line) => {
  const req = JSON.parse(line)
  const data = {
    get_state: {
      sessionFile,
      model,
      thinkingLevel: 'medium',
      isStreaming,
      isCompacting: false,
      pendingMessageCount: 0
    },
    get_available_models: { models: [model] },
    get_commands: { commands: [] },
    get_session_stats: { tokens: { input: 10, output: 20, total: 30 } }
  }
  write({
    id: req.id,
    type: 'response',
    command: req.type,
    success: true,
    data: data[req.type] ?? {}
  })
  if (req.type !== 'prompt') {
    return
  }
  const prompt = {
    message: req.message,
    session: process.pid,
    openUiSkill,
    scratch: Boolean(scratch)
  }
  fs.appendFileSync(path.join(dir, 'prompts.jsonl'), `${JSON.stringify(prompt)}\n`)
  isStreaming = true
  timestamp = Date.now()
  text = ''
  write({ type: 'agent_start' })
  write({ type: 'message_start', message: message() })
  if (req.message === 'Show the weekly report') {
    streamReport()
  } else if (req.message === 'Show the report source') {
    finish(`${report}\n\`\`\``)
  } else if (req.message === 'Choose the next report') {
    finish(
      [
        '```openui',
        'root = Card("Next report", [next])',
        'next = Form("report", [period, note], "Send selection")',
        'period = Choice("period", "Frequency", ["Weekly", "Monthly"], true)',
        'note = Input("note", "Comments")',
        '```'
      ].join('\n')
    )
  } else if (req.message === 'Show a broken card') {
    finish(
      '```openui\nroot = Card("Missing metric", [metric])\nmetric = UnknownWidget("Backlog")\n```'
    )
  } else if (req.message.startsWith('OpenUI ')) {
    const submission = JSON.parse(req.message.slice('OpenUI '.length))
    finish(submission.form ? 'Selection received by Pi.' : 'Report received by Pi.')
  } else {
    finish('Unexpected Pi prompt.')
  }
})
