import { translate } from '@/i18n/i18n'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import type { SettingsSearchEntry } from '../search/settings-search'
import { getChatVisualsTitle } from './chat-openui-search'

export const getChatInlineVisualsSearchEntry = createLocalizedCatalog((): SettingsSearchEntry => ({
  targetSectionId: 'chat-inline-visuals',
  title: translate('settings.pages.chat.inlineVisuals', 'Inline HTML visuals'),
  description: translate(
    'settings.pages.chat.inlineVisualsCopy',
    'View HTML charts and SVG graphics directly in chat.'
  ),
  keywords: [
    getChatVisualsTitle(),
    'Inline visuals',
    'diagram',
    'mockup',
    '卡片',
    '图形',
    '图表',
    '可视化'
  ]
}))
