// Only the declarative subset described by the bundled skill reaches the evaluator.
// In particular, a small DAG of forward references can expand into a very large tree.
const MAX_BYTES = 64 * 1024
const MAX_DEPTH = 12
const MAX_NODES = 256
const MAX_VALUES = 4096
const encoder = new TextEncoder()
const components = [
  'Card',
  'Text',
  'Badge',
  'KPI',
  'Table',
  'LineChart',
  'BarChart',
  'Steps',
  'Timeline',
  'Grid',
  'Tabs',
  'Tab',
  'Form',
  'Input',
  'Select',
  'Choice',
  'Checkbox',
  'Button'
]

function isName(name: string): boolean {
  return (
    /^[A-Za-z_][A-Za-z0-9_]*$/.test(name) && !(name in Object.prototype) && name !== 'prototype'
  )
}

type Budget = { nodes: number; values: number; depth: number }
type Statement = Budget & { references: { name: string; depth: number }[] }

// The SDK handles partial strings and lists while streaming. Count only actual tokens,
// never parentheses, script markers or action names inside quoted user-facing text.
function scan(line: string, streaming: boolean): Statement | null {
  const result: Statement = { nodes: 0, values: 0, depth: 0, references: [] }
  const token = /[A-Za-z_][A-Za-z_0-9]*|-?\d+(?:\.\d+)?(?:[Ee][+-]?\d+)?|[^\s]/y
  const stack: string[] = []
  let expectsValue = true
  let at = 0
  while (at < line.length) {
    if (/\s/.test(line[at]!)) {
      at++
      continue
    }
    token.lastIndex = at
    const part = token.exec(line)?.[0]
    if (!part) {
      return null
    }
    at = token.lastIndex
    if (part === ')' || part === ']') {
      if (stack.pop() !== part) {
        return null
      }
      expectsValue = false
      continue
    }
    if (part === ',') {
      if (expectsValue || !stack.length) {
        return null
      }
      expectsValue = true
      continue
    }
    if (!expectsValue || ++result.values > MAX_VALUES) {
      return null
    }
    expectsValue = false
    if (part === '"') {
      let closed = false
      while (at < line.length) {
        const ch = line[at++]
        if (ch === '\\') {
          at++
        } else if (ch === '"') {
          closed = true
          break
        }
      }
      if (!closed && !streaming) {
        return null
      }
    } else if (part === '[') {
      stack.push(']')
      expectsValue = true
    } else if (/^[-0-9]/.test(part)) {
      if (!Number.isFinite(Number(part))) {
        return null
      }
    } else if (part !== 'true' && part !== 'false' && part !== 'null') {
      if (!isName(part)) {
        return null
      }
      while (at < line.length && /\s/.test(line[at]!)) {
        at++
      }
      if (line[at] === '(') {
        if (!components.includes(part)) {
          return null
        }
        at++
        result.nodes++
        stack.push(')')
        expectsValue = true
      } else {
        result.references.push({ name: part, depth: stack.length })
      }
    }
    result.depth = Math.max(result.depth, stack.length)
    if (result.depth > MAX_DEPTH) {
      return null
    }
  }
  return streaming || (!expectsValue && stack.length === 0) ? result : null
}

export function isSafeOpenUiProgram(text: string, streaming: boolean): boolean {
  if (
    text.length > MAX_BYTES ||
    (text.length > MAX_BYTES / 3 && encoder.encode(text).length > MAX_BYTES)
  ) {
    return false
  }
  const statements = new Map<string, Statement>()
  const lines = text.trim().split(/\r\n?|\n/)
  for (const [index, line] of lines.entries()) {
    if (!line.trim()) {
      continue
    }
    const tail = streaming && index === lines.length - 1
    const equals = line.indexOf('=')
    if (equals === -1 && tail && isName(line.trim())) {
      break
    }
    const name = line.slice(0, equals).trim()
    if (equals === -1 || !isName(name) || statements.has(name) || statements.size >= MAX_NODES) {
      return false
    }
    const body = line.slice(equals + 1).trim()
    if (name === 'root' && !tail && !/^Card\s*\(/.test(body)) {
      return false
    }
    const statement = scan(body, tail)
    if (!statement) {
      return false
    }
    statements.set(name, statement)
  }
  if (!streaming && !statements.has('root')) {
    return false
  }

  const visited = new Map<string, Budget | null>()
  function measure(name: string, level: number): Budget | null {
    if (level > MAX_DEPTH) {
      return null
    }
    if (visited.has(name)) {
      return visited.get(name) ?? null
    }
    const statement = statements.get(name)
    if (!statement) {
      return streaming ? { nodes: 0, values: 0, depth: 0 } : null
    }
    visited.set(name, null) // Cycle until the subtree is complete.
    let { nodes, values, depth } = statement
    for (const ref of statement.references) {
      const child = measure(ref.name, level + 1)
      if (!child) {
        return null
      }
      nodes += child.nodes
      values += child.values
      depth = Math.max(depth, Math.max(1, ref.depth) + child.depth)
      if (nodes > MAX_NODES || values > MAX_VALUES || depth > MAX_DEPTH) {
        return null
      }
    }
    const budget = { nodes, values, depth }
    visited.set(name, budget)
    return budget
  }
  for (const name of statements.keys()) {
    const budget = measure(name, 0)
    if (!budget || budget.nodes > MAX_NODES) {
      return false
    }
  }
  return true
}
