import { opendir } from 'node:fs/promises'
import { devNull } from 'node:os'
import type { InspectRequest } from '../../../shared/bots/bot-inspect'
import { redactBotText } from '../../../shared/bots/bot-text-scan'
import {
  getRepoExecutionHostId,
  LOCAL_EXECUTION_HOST_ID
} from '../../../shared/execution-host/execution-host'
import type { Repo } from '../../../shared/repository/repo-types'
import type { Project } from '../../../shared/project/project-types'
import { gitExecFileAsync } from '../../git/command-runner/git-exec-file'
import { runBundledRipgrepTextSearch } from '../../ripgrep/bundled-ripgrep-text-search'
import { readScopedFile, scopedDirectory } from './scoped-file'

const MAX_OUTPUT = 32_768
const PRIVATE =
  /(?:^|\/)(?:\.git|\.env(?:\..*)?|\.ssh|\.aws|\.npmrc|\.netrc|id_rsa|[^/]*\.(?:key|p12|pem))(?:\/|$)/iu

export type InspectionRoot = { root: string; git: boolean }

/** Only a member of the live bound project can supply a path. A missing repo never falls back to a saved path. */
export function inspectionRoot(
  project: Pick<Project, 'members' | 'sourceRepoIds'>,
  repos: readonly Repo[],
  member?: string
): InspectionRoot {
  const roots = project.members?.length
    ? project.members
    : project.sourceRepoIds.map((id) => ({ id, repoId: id, kind: 'git' as const }))
  const target = member ? roots.find((entry) => entry.id === member) : roots[0]
  if (
    target &&
    (!('sourceHostId' in target) ||
      !target.sourceHostId ||
      target.sourceHostId === LOCAL_EXECUTION_HOST_ID)
  ) {
    if (target.repoId) {
      const repo = repos.find((entry) => entry.id === target.repoId)
      if (repo && getRepoExecutionHostId(repo) === LOCAL_EXECUTION_HOST_ID && !repo.connectionId) {
        return { root: repo.path, git: target.kind === 'git' && repo.kind !== 'folder' }
      }
    } else if ('sourcePath' in target && target.sourcePath) {
      return { root: target.sourcePath, git: target.kind === 'git' }
    }
  }
  throw new Error('No local project member is authorized.')
}

function output(text: string, truncated = false) {
  return {
    text: redactBotText(text.slice(0, MAX_OUTPUT)).text,
    truncated: truncated || text.length > MAX_OUTPUT
  }
}

const gitReads = {
  status: ['status', '--short', '--untracked-files=normal', '--ignore-submodules=all'],
  diff: ['diff', '--no-ext-diff', '--no-textconv', '--ignore-submodules=all', '--no-color'],
  log: ['log', '--max-count=20', '--format=%h %cs %s', '--no-show-signature', '--no-color']
}

async function gitRead(root: string, action: keyof typeof gitReads) {
  // Never discover a parent checkout, follow a gitfile, run clean filters or follow include directives.
  const dir = await scopedDirectory(root, '.git')
  const config = await readScopedFile(dir, 'config', 64 * 1024)
  if (
    /^\s*\[\s*(?:include|filter|extensions|submodule)|^\s*(?:worktree|fsmonitor|sshcommand)\s*=/imu.test(
      config
    )
  ) {
    throw new Error('Unsupported repository configuration.')
  }
  const { stdout } = await gitExecFileAsync(
    [
      '--no-pager',
      '--no-optional-locks',
      '-c',
      'core.fsmonitor=false',
      '-c',
      `core.hooksPath=${devNull}`,
      '-c',
      'log.showSignature=false',
      ...gitReads[action],
      '--',
      '.',
      ...[
        '.env',
        '.env.*',
        '*.pem',
        '*.key',
        '*.p12',
        '.npmrc',
        '.netrc',
        'id_rsa',
        '.ssh/**',
        '.aws/**'
      ].map((name) => `:(exclude,glob,icase)**/${name}`)
    ],
    {
      cwd: root,
      timeout: 5000,
      maxBuffer: 256 * 1024,
      optionalLocksDisabled: true,
      env: {
        PATH: process.env.PATH,
        SystemRoot: process.env.SystemRoot,
        GIT_DIR: dir,
        GIT_WORK_TREE: root,
        GIT_CONFIG_NOSYSTEM: '1',
        GIT_CONFIG_GLOBAL: devNull,
        GIT_NO_LAZY_FETCH: '1',
        GIT_TERMINAL_PROMPT: '0'
      }
    }
  )
  return output(stdout)
}

export async function inspectProject(scope: InspectionRoot, request: InspectRequest) {
  const { action, path = '', query } = request
  if (PRIVATE.test(path)) {
    throw new Error('Private path.')
  }
  if (action === 'read') {
    return output(await readScopedFile(scope.root, path, 256 * 1024))
  }
  const root = await scopedDirectory(scope.root, path)
  if (action === 'list') {
    const entries: string[] = []
    for await (const entry of await opendir(root)) {
      if (PRIVATE.test(entry.name) || (!entry.isDirectory() && !entry.isFile())) {
        continue
      }
      if (entries.length === 200) {
        return output(entries.join('\n'), true)
      }
      entries.push(entry.name + (entry.isDirectory() ? '/' : ''))
    }
    return output(entries.join('\n'))
  }
  if (action === 'search') {
    if (!query) {
      throw new Error('A literal query is required.')
    }
    const result = await runBundledRipgrepTextSearch({
      options: {
        query,
        rootPath: root,
        maxResults: 40,
        useRegex: false,
        excludePattern: '.env*,.ssh,.aws,*.pem,*.key,*.p12,.npmrc,.netrc,id_rsa'
      },
      rootPath: root,
      resultRootPath: root,
      onSpawn: () => () => undefined
    })
    const lines: string[] = []
    for (const file of result.files) {
      const name = file.relativePath.replaceAll('\\', '/')
      if (PRIVATE.test(name)) {
        continue
      }
      // Validate matched paths again before exposing any text, including hard links.
      const body = await readScopedFile(root, name, 5 * 1024 * 1024)
      const rows = body.split('\n')
      for (const hit of file.matches) {
        lines.push(`${name}:${hit.line}: ${rows[hit.line - 1]?.slice(0, 500) ?? ''}`)
      }
    }
    return output(lines.join('\n'), result.truncated)
  }
  if (!scope.git || path) {
    throw new Error('Git inspection requires an authorized repository root.')
  }
  return gitRead(root, action)
}
