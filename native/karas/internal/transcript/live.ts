// Launch-local pi/omp extension. Adapted from Alma's pilive_extension (LICENSE.alma).
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

import openUI from '../../../../resources/native-chat-visuals/skills/karas-openui/SKILL.md' with { type: 'text' }

export default function (pi) {
  const dir = fs.realpathSync(path.dirname(fileURLToPath(import.meta.url)))
  const output = path.join(dir, 'live.json')
  let session, timer, pending
  const shell = new Map()
  const schedule = () => { timer ??= setTimeout(flush, 120) }

  function flush() {
    clearTimeout(timer)
    timer = undefined
    try {
      const temp = `${output}.${process.pid}.tmp`
      fs.writeFileSync(temp, JSON.stringify({ session, pending, shell: [...shell.values()] }), { mode: 0o600 })
      fs.renameSync(temp, output)
    } catch {
      // An unavailable transcript must not interrupt the agent.
    }
  }

  async function bind(_, ctx) {
    pending = session = undefined
    shell.clear()
    const manager = ctx.sessionManager
    const file = manager.getSessionFile?.()
    if (file && fs.existsSync(path.dirname(file)) && (fs.realpathSync(path.dirname(file)) === dir || file === process.env.KARAS_OMP_RESUME)) {
      session = { file: path.basename(file), id: manager.getSessionId(), cwd: manager.getCwd() }
      try {
        // OMP otherwise defers persistence of user messages and !commands.
        await manager.ensureOnDisk?.()
      } catch {}
    }
    flush()
  }

  pi.on('session_start', bind)
  pi.on('session_switch', bind)
  pi.on('before_agent_start', ({ prompt, systemPrompt }) => {
    if (typeof prompt !== 'string' || !/openui/i.test(prompt) || prompt.startsWith('OpenUI {')) return
    // OMP sends prompt sections. pi sends the joined prompt.
    if (Array.isArray(systemPrompt)) return { systemPrompt: [...systemPrompt, openUI] }
    if (typeof systemPrompt === 'string') return { systemPrompt: systemPrompt + '\n\n' + openUI }
  })
  // Alma's pilive_extension: preserve block positions so the saved message can
  // replace an in-flight one by timestamp, even when tools interleave with text.
  function update({ message }) {
    if (!session || message?.role !== 'assistant' || !Array.isArray(message.content)) return
    pending = {
      timestamp: message.timestamp,
      content: message.content.map(block => {
        if (block.type === 'text') return { type: 'text', text: block.text }
        if (block.type === 'toolCall') return { type: 'toolCall', id: block.id, name: block.name, arguments: block.arguments }
        return null
      })
    }
    schedule()
  }
  pi.on('message_start', update)
  pi.on('message_update', update)
  pi.on('message_end', event => {
    if (event.message?.role !== 'assistant') return
    update(event)
    flush()
  })
  pi.on('tool_execution_start', event => {
    pending = undefined
    if (event.toolName === 'bash') {
      const data = { toolName: event.toolName, toolCallId: event.toolCallId, startedAt: new Date().toISOString() }
      shell.set(event.toolCallId, { type: 'custom', customType: 'tool_execution_start', data })
    }
    flush()
  })
  pi.on('tool_execution_update', event => {
    const call = shell.get(event.toolCallId)
    const details = event.partialResult?.details
    const trace = details?.trace
    if (!call || !Array.isArray(trace?.units) || typeof trace.script !== 'string' || trace.script.length > 65536) return
    // Omit expanded argv, environment, output and history. Offsets address the original script.
    const units = trace.units.filter(u => Number.isInteger(u.at)).slice(0, 256).map(u => ({
      at: u.at, bytes: u.bytes,
      nodes: u.nodes.filter(n => n.k === 'simple').slice(0, 256).map(({ k, lo, hi, state, ns, at, end_ns, runs, st }) =>
        ({ k, lo, hi, state, ns, at, end_ns, runs, st }))
    }))
    call.customType = 'tool_execution_update'
    call.data.details = { wallTimeMs: details.wallTimeMs, trace: { script: trace.script, t_ns: trace.t_ns, status: trace.status, units } }
    schedule()
  })
  pi.on('tool_execution_end', event => {
    if (shell.delete(event.toolCallId)) schedule()
  })
  for (const event of ['turn_end', 'agent_end', 'session_shutdown']) {
    pi.on(event, () => {
      pending = undefined
      shell.clear()
      flush()
    })
  }
}
