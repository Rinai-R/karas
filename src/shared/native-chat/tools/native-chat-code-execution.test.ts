import { expect, it } from 'vitest'
import { codeExecution, executionOutput } from './native-chat-code-execution'
import { nativeChatToolLineView } from './native-chat-tool-line-view'
import {
  briefToolArg,
  createToolInputDisplay,
  describeToolInput,
  summarizeToolInput,
  summarizeToolRun
} from './native-chat-tool-summary'

it.each([
  ['py', 'python', 'Python'],
  ['js', 'javascript', 'JavaScript'],
  ['ts', 'typescript', 'TypeScript'],
  ['sh', 'bash', 'Bash'],
  ['bash', 'bash', 'Bash'],
  ['sql', 'sql', 'SQL']
])('labels %s execution without serialized arguments', (language, grammar, label) => {
  const input = { language, title: 'Count rows', code: 'count()' }
  const view = nativeChatToolLineView({
    type: 'tool-call',
    name: 'execute_code',
    input: JSON.stringify(input)
  })
  expect(view.label).toMatchObject({
    target: `${label} · Count rows`,
    commandLanguage: grammar,
    commandDetail: 'count()'
  })
  expect(view.hasDetail).toBe(true)
  for (const preview of [
    summarizeToolInput(input),
    describeToolInput(input),
    briefToolArg(input)
  ]) {
    expect(preview).toBe(`${label} · Count rows`)
  }
  expect(createToolInputDisplay(input).formatDetail()).toBe('count()')
})

it('uses the first nonblank line and preserves real stdout even when it resembles code', () => {
  const execution = codeExecution({ language: 'py', code: '\n  print(1)\nprint(2)' })!
  expect(execution.title).toBe('print(1)')
  expect(executionOutput(execution, execution.code)).toBe(execution.code)
  expect(executionOutput(execution, `${execution.code}\n1\n2`)).toBe('1\n2')
  const different = '[py] Log\nprint(11)\n11'
  expect(executionOutput(execution, different)).toBe(different)
  expect(codeExecution({ code: 'exit' })).toBeNull()
  expect(codeExecution(null, 'read', different)).toBeNull()
})

it('separates a replayed eval status with or without stored arguments', () => {
  const output = '[py] Count\r\nprint(3)\r\n[backgrounded as sample]'
  for (const input of [null, output, { language: 'py', code: 'print(3)', title: 'Count' }]) {
    const view = nativeChatToolLineView(
      { type: 'tool-call', name: 'eval', input },
      input === output ? undefined : { type: 'tool-result', output }
    )
    expect(view.label?.target).toBe('Python · Count')
    expect(view.label?.commandDetail).toBe('print(3)')
    expect(executionOutput(view.label!.execution!, view.body!.output)).toBe(
      '[backgrounded as sample]'
    )
  }
})

it('does not expose partial JSON while eval is running', () => {
  const view = nativeChatToolLineView({
    type: 'tool-call',
    name: 'eval',
    state: 'running',
    input: '{"language":"py","code":"'
  })
  expect(view.label?.target).toBe('')
  expect(
    summarizeToolRun([{ type: 'tool-call', name: 'eval', input: '{"language":"py","code":"' }])
  ).toBe('eval')
  expect(
    summarizeToolRun([{ type: 'tool-call', name: 'eval', input: '[ts] Check\nconst ok = true' }])
  ).toBe('eval TypeScript · Check')
})
