import type { PluginHostListEntry } from '../../../../../shared/plugins/plugin-list-entry'
import { isPluginEnabled, pluginNeedsReview } from '../presentation/plugin-status-presentation'
import { applyPluginThemesNow } from './plugin-theme-apply'

export async function toggleInstalledPlugin(
  plugin: PluginHostListEntry,
  apply: (plugins: PluginHostListEntry[]) => void,
  showReview: (key: string) => void
): Promise<void> {
  const { pluginKey } = plugin
  const enabled = !isPluginEnabled(plugin)
  const plugins = await window.api.plugins.setEnabled({ pluginKey, enabled })
  apply(plugins)
  if (!enabled) {
    return
  }
  const next = plugins.find((entry) => entry.pluginKey === pluginKey)
  if (!next) {
    return
  }
  if (pluginNeedsReview(next)) {
    showReview(pluginKey)
  } else if (isPluginEnabled(next)) {
    void applyPluginThemesNow(pluginKey).catch(() => false)
  }
}
