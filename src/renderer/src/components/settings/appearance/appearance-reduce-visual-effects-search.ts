import type { SettingsSearchEntry } from '../search/settings-search'
import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import { searchKeywordTranslator } from '../search/settings-search-keywords'

export function getReduceVisualEffectsEntry(t: Translate = translate): SettingsSearchEntry {
  const translateSearchKeyword = searchKeywordTranslator(t)
  return {
    title: t('settings.appearance.reduceVisualEffects.08c854149e', 'Reduce visual effects'),
    description: t(
      'settings.appearance.reduceVisualEffects.description',
      'Turn off blur behind dialogs and menus, and window translucency after a restart. Helps remote desktops and machines without a GPU.'
    ),
    keywords: [
      ...translateSearchKeyword('settings.appearance.reduceVisualEffects.keywords.blur', 'blur'),
      ...translateSearchKeyword(
        'settings.appearance.reduceVisualEffects.keywords.transparency',
        'transparency'
      ),
      ...translateSearchKeyword(
        'settings.appearance.reduceVisualEffects.keywords.performance',
        'performance'
      ),
      ...translateSearchKeyword(
        'settings.appearance.reduceVisualEffects.keywords.remote',
        'remote'
      ),
      ...translateSearchKeyword('settings.appearance.reduceVisualEffects.keywords.gpu', 'gpu')
    ]
  }
}
