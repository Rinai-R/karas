// Resolve on the execution host; a client’s install paths are meaningless remotely.

import { join } from 'node:path'
import { getAppEnvironment, hasAppEnvironment } from '../../../shared/app-lifecycle/app-environment'
import {
  currentWorkerEntryLayout,
  resolveDevCheckoutRoot
} from '../../worker-threads/worker-thread-entry-path'

const PLUGIN_DIR_NAME = 'native-chat-visuals'
export const NATIVE_CHAT_VISUALS_SKILL_NAME = 'karas-chat-visuals'

export const NATIVE_CHAT_OPEN_UI_SKILL_NAME = 'karas-openui'

export function nativeChatVisualsPluginSources(): string[] {
  const candidates: string[] = []
  if (process.resourcesPath) {
    candidates.push(join(process.resourcesPath, PLUGIN_DIR_NAME))
  }
  const packaged = hasAppEnvironment() && getAppEnvironment().isPackaged()
  if (packaged) {
    // Plain-Node karasd uses its app root; packaged installs must never fall back to launch-directory checkouts.
    candidates.push(join(getAppEnvironment().getAppPath(), PLUGIN_DIR_NAME))
    return candidates
  }
  for (const root of [
    hasAppEnvironment() ? getAppEnvironment().getAppPath() : null,
    // Never process.cwd(): a cloned repo could plant resources/native-chat-visuals skills there.
    resolveDevCheckoutRoot(currentWorkerEntryLayout(__dirname))
  ]) {
    if (root) {
      candidates.push(join(root, 'resources', PLUGIN_DIR_NAME))
    }
  }
  return candidates
}
