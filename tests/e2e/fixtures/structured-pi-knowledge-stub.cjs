const fs = require('node:fs')
const path = require('node:path')
const readline = require('node:readline')
const { pathToFileURL } = require('node:url')

const [dir, ...args] = process.argv.slice(2)
if (args.includes('--version') || args.includes('-v')) {
  process.stdout.write('1.8.0\n')
  process.exit(0)
}
const argument = (name) => args[args.indexOf(name) + 1]
const sessionFile = args.includes('--session')
  ? argument('--session')
  : path.join(dir, 'session.jsonl')
fs.mkdirSync(path.dirname(sessionFile), { recursive: true })
fs.writeFileSync(
  sessionFile,
  `${JSON.stringify({ type: 'session', version: 3, id: 'fixture', cwd: process.cwd() })}\n`
)
const model = { provider: 'local', id: 'fixture', name: 'Fixture', reasoning: false }
const write = (frame) => process.stdout.write(`${JSON.stringify(frame)}\n`)

async function answer() {
  const prompt = fs.readFileSync(argument('--append-system-prompt'), 'utf8')
  if (
    !prompt.includes('bots guide') ||
    prompt.includes('pull_request_review_comment') ||
    prompt.length > 9500
  ) {
    return `Unexpected preamble length ${prompt.length}`
  }
  const extensions = args.filter((arg, index) => args[index - 1] === '--extension')
  const [extension] = extensions
  if (
    extensions.length !== 1 ||
    !extension.endsWith('karas-private.ts') ||
    !['--no-extensions', '--no-mcp', '--no-builtin-tools'].every((flag) => args.includes(flag))
  ) {
    return 'Missing restricted extension'
  }
  const hooks = new Map()
  let active, tool
  const register = (await import(pathToFileURL(extension).href)).default
  register({
    on: (name, callback) => hooks.set(name, callback),
    getActiveTools: () => active,
    setActiveTools: (names) => {
      active = names
    },
    registerTool: (entry) => {
      tool = entry
    }
  })
  if (
    process.env.KARAS_PRIVATE_PROOF ||
    process.env.KARAS_PI_BOT_TOOLS ||
    globalThis[Symbol.for('karas.KARAS_PI_BOT_TOOLS')]
  ) {
    return 'Shared private credentials'
  }
  let reused = false
  register({
    on: () => {},
    registerTool: () => {
      reused = true
    }
  })
  if (reused) {
    return 'Reused private credentials'
  }
  hooks.get('session_start')()
  if (active.join() !== 'karas_private' || !hooks.get('tool_call')({ toolName: 'bash' }).block) {
    return 'Unrestricted launch'
  }
  const call = async (action, input = {}) => {
    const result = await tool.execute('fixture', { command: 'knowledge', action, ...input })
    return result.content[0].text
  }
  const source = 'handbook'
  const domain = 'navigation'
  const raw = await call('query', { query: 'reconnect' })
  if (!raw.startsWith('{')) {
    return `Query failed. ${raw}`
  }
  const hit = JSON.parse(raw).results[0]
  const restricted = await call('read', { source, domain: 'archive' })
  if (!restricted.includes('refused') || raw.includes('hidden-sentinel')) {
    return 'Scope failure'
  }
  const proposal = {
    domain,
    section: hit.title,
    oldVersion: hit.version,
    oldFact: hit.text,
    newConclusion: 'Keep the current tab on reconnect.',
    evidence: 'Fixture case 42',
    verifiedAt: '2026-11-01',
    applicableVersion: 'v2'
  }
  const created = JSON.parse(await call('propose', { source, proposal })).proposal
  const pending = JSON.parse(await call('proposals')).proposals
  if (!pending.some((entry) => entry.id === created.id && entry.status === 'pending')) {
    return 'Missing proposal'
  }
  return `${hit.text}\n\nSource ${hit.source} · ${hit.domain} · lines ${hit.startLine}–${hit.endLine}\n\nArchive access refused. Revision pending review.\n\nPrivate preamble ${prompt.length} characters.`
}

readline.createInterface({ input: process.stdin, crlfDelay: Infinity }).on('line', async (line) => {
  const req = JSON.parse(line)
  const data = {
    get_state: {
      sessionFile,
      model,
      thinkingLevel: 'medium',
      isStreaming: false,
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
  write({ type: 'agent_start' })
  const timestamp = Date.now()
  write({ type: 'message_start', message: { role: 'assistant', timestamp, content: [] } })
  const text = await answer().catch(
    (error) => `Fixture failed. ${error.name} ${error.message.slice(0, 100)}`
  )
  const message = { role: 'assistant', timestamp, content: [{ type: 'text', text }] }
  write({
    type: 'message_update',
    assistantMessageEvent: { type: 'text_delta', contentIndex: 0, delta: text },
    message
  })
  write({
    type: 'message_update',
    assistantMessageEvent: { type: 'text_end', contentIndex: 0, content: text },
    message
  })
  write({ type: 'message_end', message })
  write({ type: 'agent_end' })
  write({ type: 'agent_settled' })
})
