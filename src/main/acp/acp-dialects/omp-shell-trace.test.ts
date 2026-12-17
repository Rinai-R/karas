import { describe, expect, it } from 'vitest'
import { extractOmpShellCommandSteps } from './omp-shell-trace'
import { OMP_ACP_DIALECT } from './omp-dialect'

describe('extractOmpShellCommandSteps', () => {
  it('extracts completed, failed, running, and skipped pipeline steps with timings and exit codes', () => {
    const script = 'cd /tmp && echo "中文测试" && false && ls -la'
    const bytes = Buffer.from(script, 'utf8')
    const span = (sub: string) => {
      const lo = bytes.indexOf(Buffer.from(sub, 'utf8'))
      return { lo, hi: lo + Buffer.byteLength(sub, 'utf8') }
    }
    const s0 = span('cd /tmp')
    const s1 = span('echo "中文测试"')
    const s2 = span('false')
    const s3 = span('ls -la')

    const steps = extractOmpShellCommandSteps({
      script,
      t_ns: 25_000_000,
      units: [
        {
          at: 0,
          nodes: [
            { k: 'and_or', lo: 0, hi: bytes.length, state: 'fail' },
            { k: 'pipeline', ...s0, p: 0, state: 'ok' },
            {
              k: 'simple',
              ...s0,
              p: 1,
              state: 'ok',
              st: 0,
              ns: 4_600_000,
              at: 100_000,
              end_ns: 4_700_000
            },
            { k: 'pipeline', ...s1, p: 0, state: 'ok' },
            {
              k: 'simple',
              ...s1,
              p: 3,
              state: 'ok',
              st: 0,
              ns: 12_100_000,
              at: 4_800_000,
              end_ns: 16_900_000
            },
            { k: 'pipeline', ...s2, p: 0, state: 'fail' },
            {
              k: 'simple',
              ...s2,
              p: 5,
              state: 'fail',
              st: 1,
              ns: 2_000_000,
              at: 17_000_000,
              end_ns: 19_000_000
            },
            { k: 'pipeline', ...s3, p: 0, state: 'skipped' },
            { k: 'simple', ...s3, p: 7, state: 'skipped' }
          ]
        }
      ]
    })

    expect(steps).toEqual([
      { command: 'cd /tmp', state: 'completed', durationMs: 5, exitCode: 0 },
      { command: 'echo "中文测试"', state: 'completed', durationMs: 12, exitCode: 0 },
      { command: 'false', state: 'failed', durationMs: 2, exitCode: 1 },
      { command: 'ls -la', state: 'skipped' }
    ])
  })

  it('tracks live running step elapsed time from trace t_ns', () => {
    const script = 'sleep 2 && echo done'
    const steps = extractOmpShellCommandSteps({
      script,
      t_ns: 850_000_000,
      units: [
        {
          at: 0,
          nodes: [
            { k: 'and_or', lo: 0, hi: script.length, state: 'running' },
            { k: 'pipeline', lo: 0, hi: 7, p: 0, state: 'running' },
            { k: 'simple', lo: 0, hi: 7, p: 1, state: 'running', live: true, at: 50_000_000 },
            { k: 'pipeline', lo: 11, hi: 20, p: 0, state: 'pending' },
            { k: 'simple', lo: 11, hi: 20, p: 3, state: 'pending' }
          ]
        }
      ]
    })

    expect(steps).toEqual([
      { command: 'sleep 2', state: 'running', durationMs: 800 },
      { command: 'echo done', state: 'pending' }
    ])
  })

  it('surfaces commandSteps and durationMs through OMP_ACP_DIALECT.normalizeToolUpdate', () => {
    const script = 'pnpm test'
    const normalized = OMP_ACP_DIALECT.normalizeToolUpdate?.({
      toolCallId: 'call-1',
      status: 'completed',
      content: [{ type: 'content', content: { type: 'text', text: '$ pnpm test' } }],
      rawOutput: {
        content: [{ type: 'text', text: 'ok' }],
        details: {
          exitCode: 0,
          wallTimeMs: 42.4,
          trace: {
            script,
            units: [
              {
                at: 0,
                nodes: [
                  { k: 'pipeline', lo: 0, hi: script.length, state: 'ok' },
                  {
                    k: 'simple',
                    lo: 0,
                    hi: script.length,
                    p: 0,
                    state: 'ok',
                    st: 0,
                    ns: 42_000_000
                  }
                ]
              }
            ]
          }
        }
      }
    })

    expect(normalized?.rawOutput).toMatchObject({
      stdout: 'ok',
      exitCode: 0,
      durationMs: 42,
      commandSteps: [{ command: 'pnpm test', state: 'completed', durationMs: 42, exitCode: 0 }]
    })
  })
})
