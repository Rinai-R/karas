import { isRecord } from '../../agent-status/child-work/agent-status-child-work-value-guards'
import { clipAtWord } from '../../text/surrogate-safe-text-slice'
import { MAX_TOOL_PREVIEW_LENGTH } from './native-chat-tool-preview-prefix'

const languages: Record<string, [string, string]> = {
  py: ['python', 'Python'],
  python: ['python', 'Python'],
  js: ['javascript', 'JavaScript'],
  javascript: ['javascript', 'JavaScript'],
  ts: ['typescript', 'TypeScript'],
  typescript: ['typescript', 'TypeScript'],
  sh: ['bash', 'Bash'],
  bash: ['bash', 'Bash'],
  sql: ['sql', 'SQL'],
  rb: ['ruby', 'Ruby'],
  rs: ['rust', 'Rust'],
  go: ['go', 'Go']
}
function languageInfo(key: string): [string, string] {
  return Object.hasOwn(languages, key) ? languages[key] : [key, key]
}

export type CodeExecution = {
  language: string
  label: string
  title: string
  code: string
  inlineOutput?: string
}

function describe(language: string, title: string, code: string): CodeExecution {
  const key = language.trim().toLowerCase()
  const [grammar, label] = languageInfo(key)
  const line = title.trim() || code.trimStart().match(/^[^\r\n]*/)?.[0] || ''
  return { language: grammar, label, title: clipAtWord(line, MAX_TOOL_PREVIEW_LENGTH), code }
}

const heading = /^\[([\w+#.-]+)\][ \t]*([^\r\n]*)\r?\n/
const status =
  /^(?:\[backgrounded as |\[took |\[exit code |Traceback \(most recent call last\):|(?:stdout|stderr|output):[ \t]*\r?$)/im

/** Only eval uses the bracketed transcript format. Ordinary tool output may start with arbitrary tags. */
export function codeExecution(
  input: unknown,
  name?: string,
  output?: string
): CodeExecution | null {
  const evalCall = name?.toLowerCase() === 'eval'
  if (
    isRecord(input) &&
    typeof input.code === 'string' &&
    (evalCall || typeof input.language === 'string')
  ) {
    return describe(
      typeof input.language === 'string' ? input.language : '',
      typeof input.title === 'string' ? input.title : '',
      input.code
    )
  }
  if (!evalCall) {
    return null
  }
  const text = typeof input === 'string' && heading.test(input) ? input : (output ?? '')
  const match = heading.exec(text)
  if (match) {
    const rest = text.slice(match[0].length)
    const end = rest.search(status)
    const execution = describe(match[1], match[2], end < 0 ? rest : rest.slice(0, end).trimEnd())
    if (end >= 0 && text === input) {
      execution.inlineOutput = rest.slice(end)
    }
    return execution
  }
  if (isRecord(input)) {
    return describe(
      typeof input.language === 'string' ? input.language : '',
      typeof input.title === 'string' ? input.title : '',
      ''
    )
  }
  if (typeof input === 'string' && input.trimStart().startsWith('{')) {
    return describe('', '', '')
  }
  return null
}

export function executionSummary(execution: CodeExecution): string {
  return [execution.label, execution.title].filter(Boolean).join(' · ')
}

/** Match the whole echoed input before removing it. Identical plain stdout is still real output. */
export function executionOutput(execution: CodeExecution, output: string): string {
  const match = heading.exec(output)
  if (match && languageInfo(match[1].toLowerCase())[0] !== execution.language) {
    return output
  }
  if (!match && !output.startsWith(execution.code)) {
    return output
  }
  const rest = output.slice(match?.[0].length ?? 0).replace(/\r\n/g, '\n')
  const code = execution.code.replace(/\r\n/g, '\n').trimEnd()
  if (
    !code ||
    !rest.startsWith(code) ||
    (rest.length > code.length && rest[code.length] !== '\n')
  ) {
    return output
  }
  const tail = rest.slice(code.length).replace(/^\n/, '')
  return !match && !tail ? output : tail
}
