import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import type { SettingsSearchEntry } from '../search/settings-search'

export const getChatVisualsTitle = (t: Translate = translate): string =>
  t('settings.pages.chat.visualsTitle', 'Visuals & interactive cards')

export const getChatOpenUiSearchEntry = (t: Translate = translate): SettingsSearchEntry => ({
  targetSectionId: 'chat-openui',
  title: t('settings.pages.chat.openUi', 'OpenUI interactive cards'),
  description: t(
    'settings.pages.chat.openUiCopy',
    'Fill out forms and send choices to the agent in a reply.'
  ),
  keywords: [
    getChatVisualsTitle(t),
    'OpenUI',
    'Open UI',
    'KPI',
    'card',
    'table',
    'chart',
    'form',
    'button',
    'visualization',
    '交互卡片',
    '指标',
    '表格',
    '图表',
    '表单',
    '按钮',
    '可视化'
  ]
})
