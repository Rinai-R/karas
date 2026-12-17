import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { normalizeRuntimePathForComparison } from '../../../../../../../../shared/file-access/cross-platform-path'
import { folderWorkspaceKey } from '../../../../../../../../shared/workspace/identity/workspace-scope'
import { botsRootFolder } from '../../../../../../../bots/bot-home'
import { botsHomeCreateInput } from '../../../../../../../bots/bot-home-workspace'
import type { OrcaRuntimeService } from '../../../../../../orca-runtime'

const SCRATCH_WORKER_FOLDER = '_scratch-worker'

export function isScratchWorktreeSelector(selector: string | undefined): boolean {
  return selector === 'none' || selector === 'scratch'
}

/** Ensures a hidden folder workspace under the Bots root for repo-less structured workers (`--worktree none|scratch`). */
export async function ensureScratchWorkerWorkspace(
  runtime: Pick<OrcaRuntimeService, 'requireStore' | 'createFolderWorkspace'>,
  botsRoot: string = botsRootFolder()
): Promise<{ id: string; repoId: string }> {
  const store = runtime.requireStore()
  const folderPath = join(botsRoot, SCRATCH_WORKER_FOLDER)
  const normalizedTarget = normalizeRuntimePathForComparison(folderPath)
  const existing = store
    .getFolderWorkspaces?.()
    .find((ws) => normalizeRuntimePathForComparison(ws.folderPath) === normalizedTarget)
  if (existing) {
    return {
      id: folderWorkspaceKey(existing.id),
      repoId: existing.projectGroupId
    }
  }
  if (!store.getProjectGroups || !store.createProjectGroup) {
    throw new Error('Project groups store is unavailable for scratch worker workspace creation.')
  }
  await mkdir(folderPath, { recursive: true })
  const created = await runtime.createFolderWorkspace(
    botsHomeCreateInput(
      {
        getProjectGroups: () => store.getProjectGroups!(),
        createProjectGroup: (input) => store.createProjectGroup!(input)
      },
      botsRoot,
      {
        name: 'Scratch Worker',
        folderPath
      }
    )
  )
  return {
    id: folderWorkspaceKey(created.folderWorkspace.id),
    repoId: created.folderWorkspace.projectGroupId
  }
}
