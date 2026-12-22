import { mkdir, mkdtemp, readFile, readdir, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it, onTestFinished } from 'vitest'
import type { KnowledgeProposal } from '../../../shared/bots/bot-knowledge'
import { runKnowledge } from './index'

const draft: KnowledgeProposal = {
  domain: 'release',
  section: 'Rollback',
  oldVersion: 'v1',
  oldFact: 'Retry twice.',
  newConclusion: 'Retry once.',
  evidence: 'PR 123',
  verifiedAt: '2026-10-24',
  applicableVersion: 'v2'
}

async function fixture() {
  const base = await realpath(await mkdtemp(join(tmpdir(), 'knowledge-proposals-')))
  onTestFinished(() => rm(base, { recursive: true, force: true }))
  const root = join(base, 'source')
  const dir = join(base, 'pending', 'bot-one')
  await mkdir(root)
  await writeFile(join(root, 'README.md'), '[Release](release.md)\n[Support](support.md)')
  await writeFile(join(root, 'release.md'), '# Rollback\nRetry twice.')
  await writeFile(join(root, 'support.md'), '# Reports\nCollect evidence.')
  const grants = [{ source: 'team', root, domains: ['release', 'support'] }]
  return { root, dir, grants }
}

it('round-trips only pending, redacted proposals outside the source and rechecks grants on listing', async () => {
  const { grants, root, dir } = await fixture()
  const response = await runKnowledge(
    grants,
    {
      action: 'propose',
      source: 'team',
      proposal: {
        ...draft,
        oldFact: 'password: {{PASSWORD_3cooy565}}',
        evidence: '/var/data/trace'
      }
    },
    dir
  )
  expect(response).toMatchObject({
    proposal: {
      ...draft,
      source: 'team',
      status: 'pending',
      oldFact: '[redacted]',
      evidence: '[redacted]'
    }
  })
  if (!('proposal' in response)) {
    throw new Error('Expected a pending proposal')
  }
  const [name] = await readdir(dir)
  const stored = await readFile(join(dir, name), 'utf8')
  expect(stored).not.toMatch(/do-not-store|trace/)
  expect(stored).not.toContain(root)
  expect(await readFile(join(root, 'release.md'), 'utf8')).toBe('# Rollback\nRetry twice.')
  expect(await readFile(join(root, 'README.md'), 'utf8')).toBe(
    '[Release](release.md)\n[Support](support.md)'
  )
  expect((await readdir(root)).sort()).toEqual(['README.md', 'release.md', 'support.md'])
  await expect(runKnowledge(grants, { action: 'proposals' }, dir)).resolves.toEqual({
    proposals: [response.proposal],
    more: false
  })
  const empty = { proposals: [], more: false }
  await expect(
    runKnowledge(grants, { action: 'proposals', domain: 'support' }, dir)
  ).resolves.toEqual(empty)
  await expect(
    runKnowledge(grants, { action: 'proposals' }, join(dir, '..', 'bot-two'))
  ).resolves.toEqual(empty)
  const limited = [{ source: 'team', root, domains: ['support'] }]
  await expect(runKnowledge(limited, { action: 'proposals' }, dir)).resolves.toEqual(empty)
  const other = [{ source: 'another', root, domains: ['release'] }]
  await expect(runKnowledge(other, { action: 'proposals' }, dir)).resolves.toEqual(empty)
  await writeFile(join(root, 'README.md'), '[Support](support.md)')
  await expect(runKnowledge(grants, { action: 'proposals' }, dir)).resolves.toEqual(empty)
})

it('does not persist into a granted source or accept an unlisted target or forged lifecycle state', async () => {
  const { grants, root, dir } = await fixture()
  await expect(
    runKnowledge(
      grants,
      {
        action: 'propose',
        source: 'team',
        proposal: draft
      },
      join(root, 'nested', 'pending')
    )
  ).rejects.toThrow(/store/)
  await expect(
    runKnowledge(
      grants,
      {
        action: 'propose',
        source: 'team',
        proposal: { ...draft, domain: 'unlisted' }
      },
      dir
    )
  ).rejects.toThrow(/unavailable/)
  const forged = { ...draft, status: 'applied' }
  await expect(
    runKnowledge(
      grants,
      {
        action: 'propose',
        source: 'team',
        proposal: forged
      },
      dir
    )
  ).rejects.toThrow(/Invalid/)
  await expect(readdir(dir)).rejects.toMatchObject({ code: 'ENOENT' })
  expect((await readdir(root)).sort()).toEqual(['README.md', 'release.md', 'support.md'])
})
