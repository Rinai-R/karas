// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import type {
  NativeChatToolCallBlock,
  NativeChatToolResultBlock
} from '../../../../../../shared/native-chat/native-chat-types'
import { NativeChatToolLine } from './NativeChatToolLine'

afterEach(cleanup)

it.each(['compact', 'expanded'] as const)(
  'separates eval code from a replayed result in %s mode',
  (flowMode) => {
    const code = 'const count = 3\nconsole.log(count)'
    const { container } = render(
      <TooltipProvider>
        <NativeChatToolLine
          flowMode={flowMode}
          block={{
            type: 'tool-call',
            name: 'eval',
            input: { language: 'js', title: 'Count items', code }
          }}
          result={{ type: 'tool-result', output: `[js] Count items\n${code}\n3` }}
        />
      </TooltipProvider>
    )
    const header = screen.getByRole('button', { name: /JavaScript.*Count items/ })
    fireEvent.click(header)
    expect(screen.getByTestId('native-chat-execution-code').textContent).toBe(code)
    expect(screen.getByTestId('native-chat-execution-output').textContent).toBe('3')
    expect(container.textContent).not.toContain('[js]')
    expect(container.textContent).not.toContain('"language"')
  }
)

function commandRow(
  output: string,
  call: Partial<NativeChatToolCallBlock> = {},
  result: Partial<NativeChatToolResultBlock> = {},
  compact = false
) {
  render(
    <TooltipProvider>
      <NativeChatToolLine
        block={{ type: 'tool-call', name: 'bash', input: { command: 'run-checks' }, ...call }}
        result={{ type: 'tool-result', output, ...result }}
        flowMode={compact ? 'compact' : 'recent'}
      />
    </TooltipProvider>
  )
  return screen.getByRole('button', { name: /run-checks/ })
}

it.each([
  ['a.test.ts · 7 passed\nb.test.ts · 4 passed\n11 passed', '11 passed'],
  [
    'Test Files  4 passed (4)\n Tests  \x1b[32m37 passed\x1b[0m | 1 skipped (38)\n Duration  1s',
    '37 passed'
  ],
  ['Test Suites: 2 failed, 3 total\nTests: 4 failed, 9 passed, 13 total', '4 failed'],
  ['===== 2 skipped, 16 passed in 0.42s =====', '16 passed'],
  ['3 failed, 1 passed in 0.32s', '3 failed'],
  [
    'test result: ok. 5 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.02s\ntest result: ok. 0 passed; 0 failed; 0 ignored',
    '5 passed'
  ],
  ['test result: FAILED. 7 passed; 3 failed; 0 ignored', '3 failed'],
  [
    '--- PASS: TestA (0.01s)\n    --- PASS: TestA/sub (0.00s)\n--- PASS: TestB (0.00s)\nPASS\nok\texample/pkg\t0.05s',
    '2 passed'
  ],
  ['--- FAIL: TestA (0.01s)\nFAIL\texample/pkg\t0.01s', '1 failed'],
  ['ok  example/one  (cached)\nok  example/two  0.234s', '2 packages passed'],
  ['FAIL\texample/pkg\t0.1s\nFAIL', '1 package failed'],
  ['Process exited with code 17\nOutput:\npermission denied', 'exit 17']
])('shows the final result of %s', (output, expected) => {
  expect(commandRow(output).textContent).toContain(expected)
})

it.each([
  'Test Files  1 passed (1)',
  'docs: 4 passed yesterday',
  '7 passed parameters',
  '7 passed, pending manual verification',
  '7 passed (see last week)',
  '0 passed',
  '2 passed, 1 error in 1s',
  ''
])('ignores ambiguous output %s', (output) => {
  expect(commandRow(output).textContent).not.toMatch(/passed|failed/)
})

it('does not report success for a nonzero exit', () => {
  const row = commandRow('Tests: 8 passed, 8 total', { exitCode: 2 })
  expect(row.textContent).toContain('exit 2')
  expect(row.textContent).not.toContain('passed')
})

it('retains failed counts even on an error result', () => {
  expect(
    commandRow(
      'Tests  2 failed | 8 passed (10)',
      { state: 'failed', exitCode: 1 },
      { isError: true }
    ).textContent
  ).toContain('2 failed')
})

it.each([
  { state: 'running' },
  { state: 'failed' },
  { state: 'failed', endedAs: 'interrupted' },
  { state: 'failed', endedAs: 'unverifiable' }
] as const)('suppresses stale counts for %j', (call) => {
  expect(commandRow('5 passed', call).textContent).not.toContain('passed')
})

const firstSuite = 'test result: ok. 5 passed; 0 failed; 0 ignored'

it('counts all completed Cargo suites even with a marker inside the output', () => {
  const output = `${firstSuite}\n… (19000 bytes)\ntest result: ok. 11 passed; 0 failed; 0 ignored`
  expect(commandRow(output).textContent).toContain('16 passed')
})

it('never treats a fetchable preview as the final tally', () => {
  expect(commandRow(firstSuite, {}, { fullOutputItemId: 'full' }).textContent).not.toContain(
    'passed'
  )
})

it.each(['… (19000 bytes)', '[Karas: output truncated — 19000 bytes total, digest abc123]'])(
  'keeps the exit code and disclosure but omits partial totals for %s',
  (marker) => {
    const row = commandRow(`${firstSuite}\n${marker}`, { state: 'completed', exitCode: 0 })
    expect(row.textContent).not.toContain('passed')
    expect(row.textContent).toContain('exit 0')
    fireEvent.click(row)
    expect(screen.getByText(/test result: ok/).textContent).toContain(firstSuite)
  }
)

it.each([true, false])('leaves the original output in the disclosure (compact=%s)', (compact) => {
  const row = commandRow('8 passed', { state: 'completed', exitCode: 0 }, {}, compact)
  expect(row.textContent).toContain('8 passed')
  fireEvent.click(row)
  expect(row.textContent).not.toContain('8 passed')
  expect(screen.getByText('8 passed')).toBeTruthy()
})
