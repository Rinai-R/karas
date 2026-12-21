import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'
import type { SettingsSearchEntry } from '../search/settings-search'

export const getChatOpenUiSearchEntry = (t: Translate = translate): SettingsSearchEntry => ({
  targetSectionId: 'chat-openui',
  title: t('components.settings.nativeChat.openUiTitle', 'OpenUI cards'),
  description: t(
    'components.settings.nativeChat.openUiCopy',
    'Render forms, charts and cards locally in replies. Submissions go to this chat. Agent instructions apply to newly started chats.'
  ),
  keywords: [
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
