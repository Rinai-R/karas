import { showStartupLayoutFrames } from '../../runtime/workspace-layout/frames/workspace-layout-frame-sync'
import { showServerLayoutFrames } from '../../runtime/workspace-layout/server/server-layout-frames'

/** Start main/server layout frame streams after boot hydration. */
export function startHydratedWorkspaceLayoutStreams(): void {
  showStartupLayoutFrames()
  showServerLayoutFrames()
}
