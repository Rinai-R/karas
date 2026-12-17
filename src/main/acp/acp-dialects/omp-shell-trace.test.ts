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

  it('tracks live running step elapsed time from trace t_ns with numeric wire live=1 and live=0', () => {
    const script = 'sleep 2 && echo done'
    const steps = extractOmpShellCommandSteps({
      script,
      t_ns: 850_000_000,
      units: [
        {
          at: 0,
          nodes: [
            { k: 'and_or', lo: 0, hi: script.length, state: 'running' },
            { k: 'pipeline', lo: 0, hi: 7, p: 0, state: 'pending' },
            { k: 'simple', lo: 0, hi: 7, p: 1, state: 'pending', live: 1, at: 50_000_000 },
            { k: 'pipeline', lo: 11, hi: 20, p: 0, state: 'pending' },
            { k: 'simple', lo: 11, hi: 20, p: 3, state: 'pending', live: 0 }
          ]
        }
      ]
    })

    expect(steps).toEqual([
      { command: 'sleep 2', state: 'running', durationMs: 800 },
      { command: 'echo done', state: 'pending' }
    ])
  })

  it('deduplicates nested compound statements (if/for/while/subshell) and summarizes pipeline SIGPIPE & branches', () => {
    const script =
      'if true; then echo a && echo b; else echo c; fi && for i in 1 2; do echo $i && true; done && yes | head -n 1'
    const bytes = Buffer.from(script, 'utf8')
    const span = (sub: string) => {
      const lo = bytes.indexOf(Buffer.from(sub, 'utf8'))
      return { lo, hi: lo + Buffer.byteLength(sub, 'utf8') }
    }
    const ifSpan = span('if true; then echo a && echo b; else echo c; fi')
    const trueSpan = span('true')
    const echoA = span('echo a')
    const echoB = span('echo b')
    const echoC = span('echo c')
    const forSpan = span('for i in 1 2; do echo $i && true; done')
    const echoI = span('echo $i')
    const pipeSpan = span('yes | head -n 1')
    const yesSpan = span('yes')
    const headSpan = span('head -n 1')

    const steps = extractOmpShellCommandSteps({
      script,
      units: [
        {
          at: 0,
          nodes: [
            { k: 'and_or', lo: 0, hi: bytes.length, state: 'ok' }, // 0
            { k: 'pipeline', ...ifSpan, p: 0, state: 'ok' }, // 1
            { k: 'if', ...ifSpan, p: 1, state: 'ok' }, // 2
            {
              k: 'simple',
              ...trueSpan,
              p: 2,
              state: 'ok',
              st: 0,
              at: 1_000_000,
              end_ns: 2_000_000
            }, // 3
            { k: 'and_or', lo: echoA.lo, hi: echoB.hi, p: 2, state: 'ok' }, // 4
            { k: 'pipeline', ...echoA, p: 4, state: 'ok' }, // 5 (nested!)
            { k: 'simple', ...echoA, p: 5, state: 'ok', st: 0, at: 2_000_000, end_ns: 5_000_000 }, // 6
            { k: 'pipeline', ...echoB, p: 4, state: 'ok' }, // 7 (nested!)
            { k: 'simple', ...echoB, p: 7, state: 'ok', st: 0, at: 5_000_000, end_ns: 9_000_000 }, // 8
            { k: 'pipeline', ...echoC, p: 2, state: 'skipped' }, // 9 (nested!)
            { k: 'simple', ...echoC, p: 9, state: 'skipped' }, // 10
            { k: 'pipeline', ...forSpan, p: 0, state: 'ok' }, // 11
            { k: 'for', ...forSpan, p: 11, state: 'ok' }, // 12
            { k: 'and_or', lo: echoI.lo, hi: echoI.hi + 8, p: 12, state: 'ok' }, // 13
            { k: 'pipeline', ...echoI, p: 13, state: 'ok' }, // 14 (nested!)
            {
              k: 'simple',
              ...echoI,
              p: 14,
              state: 'ok',
              st: 0,
              at: 10_000_000,
              end_ns: 14_000_000
            }, // 15
            { k: 'pipeline', ...pipeSpan, p: 0, state: 'ok' }, // 16
            {
              k: 'simple',
              ...yesSpan,
              p: 16,
              state: 'fail',
              st: 141,
              at: 15_000_000,
              end_ns: 18_000_000
            }, // 17 (SIGPIPE)
            {
              k: 'simple',
              ...headSpan,
              p: 16,
              state: 'ok',
              st: 0,
              at: 15_000_000,
              end_ns: 17_000_000
            } // 18
          ]
        }
      ]
    })

    expect(steps).toEqual([
      {
        command: 'if true; then echo a && echo b; else echo c; fi',
        state: 'completed',
        durationMs: 8,
        exitCode: 0
      },
      {
        command: 'for i in 1 2; do echo $i && true; done',
        state: 'completed',
        durationMs: 4,
        exitCode: 0
      },
      {
        command: 'yes | head -n 1',
        state: 'completed',
        durationMs: 3,
        exitCode: 0
      }
    ])
  })

  it('maps numeric live: 1 and live: 0 directly in mapTraceState for standalone pipelines and simple-only units', () => {
    const standaloneScript = 'sleep 5 && echo done'
    const standaloneSteps = extractOmpShellCommandSteps({
      script: standaloneScript,
      t_ns: 650_000_000,
      units: [
        {
          at: 0,
          nodes: [
            { k: 'and_or', lo: 0, hi: standaloneScript.length, state: 'pending' },
            { k: 'pipeline', lo: 0, hi: 7, p: 0, state: 'pending', live: 1, at: 50_000_000 },
            { k: 'pipeline', lo: 11, hi: 20, p: 0, state: 'pending', live: 0 }
          ]
        }
      ]
    })
    expect(standaloneSteps).toEqual([
      { command: 'sleep 5', state: 'running', durationMs: 600 },
      { command: 'echo done', state: 'pending' }
    ])

    const simpleOnlyScript = 'sleep 3'
    const simpleOnlySteps = extractOmpShellCommandSteps({
      script: simpleOnlyScript,
      t_ns: 350_000_000,
      units: [
        {
          at: 0,
          nodes: [{ k: 'simple', lo: 0, hi: 7, state: 'pending', live: 1, at: 50_000_000 }]
        }
      ]
    })
    expect(simpleOnlySteps).toEqual([{ command: 'sleep 3', state: 'running', durationMs: 300 }])
  })

  it('accepts byte-array unit.source and truncates emoji without splitting UTF-16 surrogate pairs', () => {
    // Even-length ASCII prefix (8 code units) so raw .slice(0, 399) lands mid-surrogate (399 - 8 = 391).
    const longEmojiCmd = `echo ab ${'😀'.repeat(250)}`
    const sourceBytes = Array.from(Buffer.from(longEmojiCmd, 'utf8'))
    const steps = extractOmpShellCommandSteps({
      script: '',
      units: [
        {
          source: sourceBytes,
          nodes: [
            { k: 'pipeline', lo: 0, hi: sourceBytes.length, state: 'ok' },
            { k: 'simple', lo: 0, hi: sourceBytes.length, p: 0, state: 'ok', st: 0, ns: 1_000_000 }
          ]
        }
      ]
    })

    expect(steps).toHaveLength(1)
    const cmd = steps?.[0]?.command ?? ''
    expect(cmd.endsWith('…')).toBe(true)
    expect(cmd.length).toBeLessThanOrEqual(400)
    // Verify no lone surrogate code units
    expect(cmd.isWellFormed()).toBe(true)
  })

  it('preserves commandSteps and durationMs in OMP_ACP_DIALECT when stdout text equals echoed command', () => {
    const script = '$ echo hi'
    const normalized = OMP_ACP_DIALECT.normalizeToolUpdate?.({
      toolCallId: 'call-echo',
      status: 'completed',
      content: [{ type: 'content', content: { type: 'text', text: '$ echo hi' } }],
      rawOutput: {
        content: [{ type: 'text', text: '$ echo hi' }],
        details: {
          wallTimeMs: 15,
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
                    ns: 15_000_000
                  }
                ]
              }
            ]
          }
        }
      }
    })

    expect(normalized?.rawOutput).toMatchObject({
      durationMs: 15,
      commandSteps: [{ command: '$ echo hi', state: 'completed', durationMs: 15, exitCode: 0 }]
    })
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
