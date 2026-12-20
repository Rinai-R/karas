import { stripBoundedTextMarker } from '../../../../../../shared/agent-session/view/structured-agent-session-projection'
import { stripAnsiEscapeSequences } from '../../../../../../shared/terminal/protocol/escape/ansi-escape-sequences'

// Match summary lines, not per-file annotations, test suite counts or prose containing a number.
const TEST_TOTAL =
  /^(?:Tests:?\s+|=+\s*)?\d+\s+(?:passed|failed|skipped|deselected|xfailed|xpassed|todo|errors?)\b(?:\s*[,|;(]\s*\d|\s+in\s+\d|\s*=+$|$)/i
const CARGO_TOTAL = /^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed\b/
const GO_TEST = /^--- (PASS|FAIL): \S+ \([\d.]+s\)$/
const GO_PACKAGE = /^(ok|FAIL)\s+\S+\s+(?:[\d.]+s|\(cached\)|\[build failed\])$/
const EXIT = /^(?:(?:Process|Command) exited with code|exit (?:code|status):?)\s+(-?\d+)$/i

export function commandResult(output: string, exitCode: number | undefined, failed: boolean) {
  // Saved sessions can carry a clipped prefix without a fetchable full-output ID.
  if (stripBoundedTextMarker(output).truncated) {
    return { exitCode, summary: null }
  }
  let passed = 0
  let failures = 0
  let packagesPassed = 0
  let packagesFailed = 0
  let outputExit: number | undefined
  for (const [raw] of stripAnsiEscapeSequences(output).matchAll(/[^\r\n]+/g)) {
    const line = raw.trim()
    if (TEST_TOTAL.test(line)) {
      passed = Number(/\b(\d+)\s+passed\b/i.exec(line)?.[1] ?? 0)
      failures = Number(/\b(\d+)\s+failed\b/i.exec(line)?.[1] ?? 0)
      if (/\b[1-9]\d*\s+errors?\b/i.test(line)) {
        passed = 0
      }
      continue
    }
    // Cargo prints separate results per binary, including empty doc-test suites.
    const cargo = CARGO_TOTAL.exec(line)
    if (cargo) {
      passed += Number(cargo[1])
      failures += Number(cargo[2])
      continue
    }
    // Indented Go subtests are already counted by their parent. Without verbose output
    // the only known unit is a package, never infer a test count from it.
    const test = GO_TEST.exec(raw)
    if (test) {
      if (test[1] === 'PASS') {
        passed++
      } else {
        failures++
      }
      continue
    }
    const pkg = GO_PACKAGE.exec(line)
    if (pkg) {
      if (pkg[1] === 'ok') {
        packagesPassed++
      } else {
        packagesFailed++
      }
      continue
    }
    const exit = EXIT.exec(line)
    if (exit && Number.isSafeInteger(Number(exit[1]))) {
      outputExit = Number(exit[1])
    }
  }
  const code = exitCode ?? outputExit
  const error = failures > 0 || packagesFailed > 0
  const tests = error ? failures : passed
  const packages = error ? packagesFailed : packagesPassed
  const count = tests || packages
  if (!Number.isSafeInteger(count) || !count || (!error && (failed || code))) {
    return { exitCode: exitCode ?? (outputExit || undefined), summary: null }
  }
  const unit = tests ? '' : count === 1 ? ' package' : ' packages'
  return {
    exitCode: code || undefined,
    summary: { error, text: `${count}${unit} ${error ? 'failed' : 'passed'}` }
  }
}
