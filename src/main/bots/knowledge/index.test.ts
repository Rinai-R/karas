import { mkdir, mkdtemp, realpath, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it, onTestFinished } from 'vitest'
import type { KnowledgeRequest } from '../../../shared/bots/bot-knowledge'
import { runKnowledge } from './index'

async function library(readme: string, domains: string[]) {
  const base = await realpath(await mkdtemp(join(tmpdir(), 'knowledge-')))
  onTestFinished(() => rm(base, { recursive: true, force: true }))
  const root = join(base, 'notes')
  await mkdir(root)
  const write = (name: string, text: string) => writeFile(join(root, name), text)
  await write('README.md', readme)
  const grants = [{ source: 'team', root, domains }]
  const request = (input: KnowledgeRequest) => runKnowledge(grants, input, join(base, 'pending'))
  return { root, write, request }
}

it('intersects approved file stems with actual, unambiguous, readable Markdown links', async () => {
  const { root, write, request } = await library(
    [
      '[Allowed][active]',
      '',
      '[active]: ./sub/active.md#notes',
      '',
      '[Outside](../outside.md)',
      '[Remote](https://example.invalid/remote.md)',
      '[Alias](alias/alias.md)',
      '[Ungrantable](%2e%2e/outside.md)',
      '[Hidden](.private/hidden.md)',
      '[Blocked](blocked.md)',
      '[One](dup.md) [Two](sub/Dup.md)',
      '`[Inline](inline.md)`',
      '![Image](image.md)',
      '<!-- [Comment](comment.md) -->',
      '```md',
      '[Example](example.md)',
      '```',
      '## Environment setup',
      '[Inside](inside.md)'
    ].join('\n'),
    [
      'active',
      'outside',
      'remote',
      'alias',
      'hidden',
      'dup',
      'inline',
      'image',
      'comment',
      'example',
      'inside',
      'missing'
    ]
  )
  await mkdir(join(root, 'sub'))
  await mkdir(join(root, '.private'))
  for (const name of [
    'sub/active',
    '../outside',
    '.private/hidden',
    'blocked',
    'dup',
    'sub/Dup',
    'inline',
    'image',
    'comment',
    'example',
    'inside',
    'missing'
  ]) {
    await write(`${name}.md`, 'A visible fact')
  }
  await write('sub/alias.md', 'Access through links is blocked.')
  await symlink(join(root, 'sub'), join(root, 'alias'), 'junction')
  await expect(request({ action: 'list' })).resolves.toEqual({
    results: [{ source: 'team', domain: 'active', title: 'Allowed' }],
    more: false
  })
  await expect(request({ action: 'read', source: 'team', domain: 'missing' })).rejects.toThrow(
    /unavailable/
  )
  await expect(
    request({ action: 'query', domain: 'blocked', query: 'visible' })
  ).resolves.toMatchObject({ results: [] })
})

it('ranks bilingual headings and returns the original line range with inherited verification', async () => {
  const { write, request } = await library(
    '| 领域 | 关键词 |\n|---|---|\n| [发布](release.md) | rollout |\n| [工具](tools.md) | helper |',
    ['tools', 'release']
  )
  await write('tools.md', '# Tools\nCheck the 部署 guide during rollback.')
  await write(
    'release.md',
    [
      '# 发布',
      '最后核对：2026-10-11',
      '适用版本：v2.3',
      '## 部署 Rollback',
      '恢复旧版本。',
      '重新检查。',
      '## History',
      'Historical notes.'
    ].join('\r\n')
  )
  await expect(request({ action: 'query', query: '部署 Rollback' })).resolves.toMatchObject({
    results: [
      {
        source: 'team',
        domain: 'release',
        title: '部署 Rollback',
        startLine: 5,
        endLine: 6,
        verifiedAt: '2026-10-11',
        version: 'v2.3',
        text: '恢复旧版本。\n重新检查。',
        more: true
      },
      { domain: 'tools', text: 'Check the 部署 guide during rollback.' }
    ]
  })
  await expect(request({ action: 'query', query: 'rollout' })).resolves.toMatchObject({
    results: [{ domain: 'release' }, { domain: 'release' }]
  })
  await expect(
    request({ action: 'query', source: 'other', query: 'Rollback' })
  ).resolves.toMatchObject({ results: [] })
})

it('omits private descendants, credentials and local paths before matching or paging', async () => {
  const { write, request } = await library('[Guide](guide.md)', ['guide'])
  await write(
    'guide.md',
    [
      '# Guide',
      '## 环境配置',
      'needle 1',
      '### Setup',
      'needle 2',
      '## Private notes',
      'needle 3',
      '## Public',
      'Safe first line.',
      'API_KEY=needle4',
      'Authorization: Bearer needle5',
      'needle6@example.invalid',
      'C:\\workspace\\needle7',
      '/var/data/needle8',
      '密码：needle9',
      '-----BEGIN PRIVATE KEY-----',
      '',
      'needle10',
      '',
      '-----END PRIVATE KEY-----',
      'Safe last line.',
      'Access token:',
      'needle11'
    ].join('\n')
  )
  await expect(request({ action: 'query', query: 'needle' })).resolves.toEqual({
    results: [],
    more: false
  })
  const result = await request({ action: 'read', source: 'team', domain: 'guide' })
  expect(result).toMatchObject({
    results: [
      { text: 'Safe first line.', startLine: 9 },
      { text: 'Safe last line.', startLine: 21 }
    ],
    more: false
  })
  expect(JSON.stringify(result)).not.toContain('needle')
})

it('bounds combined snippets and continues a long Unicode line without skipping or splitting characters', async () => {
  const { write, request } = await library('[Guide](guide.md)', ['guide'])
  const body = '部署𠮷'.repeat(400)
  await write('guide.md', `# Guide\n${body}\n\n${body}\n\n${body}\n\nLast deployment`)
  const query = await request({ action: 'query', query: 'guide' })
  if (!('results' in query)) {
    throw new Error('Expected knowledge results')
  }
  expect(query.results).toHaveLength(3)
  const text = query.results.map((result) => ('text' in result ? result.text : '')).join('')
  expect([...text].length).toBeLessThanOrEqual(800)
  expect(text).not.toMatch(/[\uD800-\uDFFF]/u)
  const read = { source: 'team', domain: 'guide' }
  const first = await request({ action: 'read', ...read })
  if (!('results' in first) || !('cursor' in first) || !first.cursor) {
    throw new Error('Expected a continuation')
  }
  const next = { action: 'read', ...read, cursor: first.cursor } satisfies KnowledgeRequest
  const second = await request(next)
  if (!('results' in second)) {
    throw new Error('Expected knowledge results')
  }
  const start = first.results[0]
  const tail = second.results[0]
  if (!(
    'text' in start &&
    typeof start.text === 'string' &&
    'text' in tail &&
    typeof tail.text === 'string'
  )) {
    throw new Error('Expected excerpts')
  }
  expect(start.text + tail.text).toBe(body)
  await write('guide.md', '# Guide\nAn edited passage.')
  await expect(request(next)).rejects.toThrow(/changed/)
  await write('README.md', '[Something else](else.md)')
  await expect(request(next)).rejects.toThrow(/unavailable/)
})

it('does not partially index a file or README beyond its read limit', async () => {
  const { write, request } = await library('[Guide](guide.md)', ['guide'])
  await write('guide.md', 'oversized'.repeat(40_000))
  await expect(request({ action: 'list' })).resolves.toMatchObject({ results: [] })
  await write('guide.md', 'small')
  await write('README.md', `[Guide](guide.md)\n${'oversized'.repeat(8_000)}`)
  await expect(request({ action: 'list' })).resolves.toMatchObject({ results: [] })
})
