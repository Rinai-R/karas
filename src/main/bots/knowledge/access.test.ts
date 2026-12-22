import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { link, mkdir, mkdtemp, realpath, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it, onTestFinished } from 'vitest'
import { localOwnerTurn } from '../../runtime/rpc/methods/bots/private'
import type { BotActingTurn } from '../bot-request-asker'
import { privateHome } from './private-launch'
import { assertProjectSeparate, knowledgeBindings } from './bindings'
import { inspectionRoot, inspectProject } from './inspect'

async function fixture() {
  const dir = await realpath(await mkdtemp(join(tmpdir(), 'bot-scope-')))
  onTestFinished(() => rm(dir, { recursive: true, force: true }))
  const root = join(dir, 'member')
  await mkdir(root)
  return { dir, root }
}

it('requires the exact private Home with no other readers or reply destinations', () => {
  const home = { chatSessionId: 'chat', members: [], paused: false }
  expect(privateHome(home, 'chat')).toBe(true)
  expect(privateHome(home, 'reviewer')).toBe(false)
  expect(privateHome({ ...home, telegramMirror: true }, 'chat')).toBe(false)
  expect(privateHome({ ...home, slackMirror: true }, 'chat')).toBe(false)
  expect(
    privateHome(
      { ...home, shares: [{ kind: 'invite', email: 'a@example.org', addedAt: 1, shareId: 'abc' }] },
      'chat'
    )
  ).toBe(false)
})

it('rejects read-back, mixed attribution, automation and stale turn authority', () => {
  const owner: BotActingTurn = {
    turnItemId: 'active',
    rootItemId: 'first',
    typedByOwner: true,
    askers: [{ kind: 'owner' }],
    askedBy: [{ kind: 'owner' }],
    request: 'question',
    actingOnRequestId: null,
    requestIds: [],
    wokenAt: null
  }
  const reading = { turn: owner, actsFor: owner.askers, conversation: null, triggeredBy: null }
  expect(localOwnerTurn(reading, 'active')).toBe(true)
  expect(localOwnerTurn(reading, 'new')).toBe(false)
  expect(
    localOwnerTurn({ ...reading, conversation: { source: 'slack', externalId: 'other' } }, 'active')
  ).toBe(false)
  const unsafe: Partial<BotActingTurn>[] = [
    { automationRun: true },
    { readBack: true },
    { typedByAnother: true },
    { askers: [{ kind: 'unknown' }] },
    { requestIds: ['worker'] },
    { typedByOwner: undefined }
  ]
  for (const patch of unsafe) {
    expect(localOwnerTurn({ ...reading, turn: { ...owner, ...patch } }, 'active')).toBe(false)
  }
})

it('limits grants to the current project and intersects both allowlists on each call', async () => {
  const { dir, root } = await fixture()
  const profile = join(dir, 'profile')
  await mkdir(profile)
  const config = join(profile, 'bot-knowledge.json')
  const bot = { id: 'bot', projectId: 'project' }
  const key = 'x'.repeat(48)
  const debugKeyHash = createHash('sha256').update(key).digest('hex')
  await writeFile(
    config,
    JSON.stringify({
      sources: [{ source: 'desk', root, domains: ['one', 'two'] }],
      bindings: [
        {
          source: 'desk',
          botId: bot.id,
          projectId: bot.projectId,
          domains: ['one', 'three'],
          debugKeyHash
        }
      ]
    })
  )
  expect(await knowledgeBindings(bot, key, profile)).toEqual([
    { source: 'desk', root, domains: ['one'] }
  ])
  expect(await knowledgeBindings(bot, 'wrong', profile)).toEqual([])
  expect(await knowledgeBindings({ ...bot, projectId: 'other' }, undefined, profile)).toEqual([])
  expect(await knowledgeBindings({ ...bot, id: 'other' }, undefined, profile)).toEqual([])
  await expect(assertProjectSeparate(root, profile)).rejects.toThrow('overlaps')
  await expect(assertProjectSeparate(dir, profile)).rejects.toThrow('overlaps')
  await rm(config)
  expect(await knowledgeBindings(bot, key, profile)).toEqual([])
})

it('requires an unambiguous local repo even when the member has no host stamp', () => {
  const repo = { id: 'r', path: tmpdir(), displayName: 'Docs', badgeColor: '', addedAt: 1 }
  const project = { sourceRepoIds: [repo.id] }
  expect(inspectionRoot(project, [repo])).toEqual({ root: repo.path, git: true })
  for (const host of [
    { executionHostId: 'runtime:remote' },
    { executionHostId: 'ssh:' },
    { executionHostId: 'local', connectionId: 'remote' }
  ] as const) {
    expect(() => inspectionRoot(project, [{ ...repo, ...host }])).toThrow('No local project')
  }
})

it('refuses cross-root reads, aliases, private files, remote members and Git in a folder', async () => {
  const { root, dir } = await fixture()
  const member = { id: 'docs', displayName: 'Docs', sourcePath: root, kind: 'folder' as const }
  const project = { members: [member], sourceRepoIds: [] }
  const scope = inspectionRoot(project, [], 'docs')
  expect(() => inspectionRoot(project, [], 'other')).toThrow()
  expect(() =>
    inspectionRoot({ ...project, members: [{ ...member, sourceHostId: 'ssh:remote' }] }, [])
  ).toThrow()
  const outside = join(dir, 'outside')
  await writeFile(outside, 'outside')
  await link(outside, join(root, 'alias'))
  await symlink(dir, join(root, 'link'), 'junction')
  await writeFile(join(root, '.env'), 'private')
  await writeFile(join(root, 'ok'), 'visible')
  expect(await inspectProject(scope, { action: 'read', path: 'ok' })).toMatchObject({
    text: 'visible'
  })
  expect((await inspectProject(scope, { action: 'list' })).text).not.toMatch(/link|\.env/)
  for (const path of ['../outside', 'link/outside', 'alias', outside, 'C:\\outside', '.env']) {
    await expect(inspectProject(scope, { action: 'read', path })).rejects.toThrow()
  }
  await expect(inspectProject(scope, { action: 'status' })).rejects.toThrow()
})

it('searches literal text and reads status, changes and bounded history without executing filters', async () => {
  const { root } = await fixture()
  const scope = { root, git: true }
  const git = (...args: string[]) =>
    execFileSync(
      'git',
      [
        '-c',
        'user.name=Test',
        '-c',
        'user.email=test@example.org',
        '-c',
        'commit.gpgsign=false',
        ...args
      ],
      { cwd: root }
    )
  git('init', '-q')
  await writeFile(join(root, 'file.txt'), 'initial\n')
  git('add', 'file.txt')
  git('commit', '-qm', 'Initial fixture')
  await writeFile(join(root, 'file.txt'), 'updated [literal]\n')
  expect((await inspectProject(scope, { action: 'status' })).text).toContain('M file.txt')
  expect((await inspectProject(scope, { action: 'diff' })).text).toContain('+updated [literal]')
  expect((await inspectProject(scope, { action: 'log' })).text).toContain('Initial fixture')
  expect((await inspectProject(scope, { action: 'search', query: '[literal]' })).text).toContain(
    'file.txt:1: updated'
  )
  git('config', 'filter.test.clean', 'exit 1')
  await expect(inspectProject(scope, { action: 'diff' })).rejects.toThrow('Unsupported repository')
})
