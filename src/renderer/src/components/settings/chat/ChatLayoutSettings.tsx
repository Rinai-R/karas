import { useId } from 'react'
import { ChevronRight } from 'lucide-react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  NATIVE_CHAT_REASONING_DISPLAYS,
  normalizeNativeChatAppearanceSettings,
  resolveNativeChatAppearanceSettings,
  resolveNativeChatReasoningDisplay,
  type NativeChatAppearanceSettings,
  type NativeChatReasoningDisplay
} from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { useTranslate, type Translate } from '@/i18n/use-translate'
import { appStoreActions } from '@/store/actions'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { writeNativeChatAppearance } from '../../native-chat/appearance/native-chat-appearance-write'
import { NativeChatToolFlowSettingRow } from '../../native-chat/appearance/NativeChatToolFlowSettingRow'
import { Button } from '../../ui/button'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../ui/select'
import {
  getChatLayoutEntriesByKey,
  getChatLayoutTitle,
  getChatTypographyTitle,
  getChatWidthOptions
} from '../appearance/chat/chat-appearance-search'
import { getAppearanceFontEntriesByKey } from '../appearance/fonts/appearance-fonts-search'
import { SettingsRow, SettingsSegmentedControl } from '../form-controls/SettingsFormControls'
import { matchesSettingsSearch } from '../search/settings-search'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroup } from '../section-layout/SettingsGroup'

function reasoningDisplayLabel(display: NativeChatReasoningDisplay, t: Translate): string {
  switch (display) {
    case 'collapsed':
      return t('settings.pages.chat.reasoningCollapsed', 'Collapsed')
    case 'expanded':
      return t('settings.pages.chat.reasoningExpanded', 'Expanded')
    case 'hidden':
      return t('settings.pages.chat.reasoningHidden', 'Hidden')
  }
}

export function ChatLayoutSettings({
  settings,
  updateSettings,
  forceVisible: forcePage
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  forceVisible: boolean
}): React.JSX.Element | null {
  const t = useTranslate()
  const reasoningLabelId = useId()
  const query = useAppStoreKey('settingsSearchQuery')
  const title = getChatLayoutTitle(t)
  const entries = getChatLayoutEntriesByKey()
  const forceVisible = forcePage || matchesSettingsSearch(query, [{ title }])
  if (!forceVisible && !matchesSettingsSearch(query, Object.values(entries))) {
    return null
  }
  const { width } = resolveNativeChatAppearanceSettings(settings.nativeChatAppearance)
  const updateAppearance = (updates: NativeChatAppearanceSettings): void => {
    void writeNativeChatAppearance(
      (current) => normalizeNativeChatAppearanceSettings({ ...current, ...updates }),
      updateSettings
    )
  }
  return (
    <SettingsGroup
      id="chat-appearance"
      title={title}
      action={
        <Button
          variant="ghost"
          size="xs"
          className="text-muted-foreground"
          onClick={() =>
            appStoreActions.openSettingsTarget({
              pane: 'appearance',
              repoId: null,
              sectionId: getAppearanceFontEntriesByKey(t).chat.targetSectionId
            })
          }
        >
          {getChatTypographyTitle(t)}
          <ChevronRight className="size-3.5" />
        </Button>
      }
    >
      <SearchableSetting
        {...entries.width}
        id={entries.width.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsRow
          label={entries.width.title}
          control={
            <SettingsSegmentedControl
              value={width}
              onChange={(next) => updateAppearance({ width: next, contentMaxWidthPx: undefined })}
              options={getChatWidthOptions(t)}
              ariaLabel={entries.width.title}
            />
          }
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.toolCalls}
        id={entries.toolCalls.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <NativeChatToolFlowSettingRow settings={settings} update={updateAppearance} />
      </SearchableSetting>
      <SearchableSetting
        {...entries.reasoning}
        id={entries.reasoning.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsRow
          label={entries.reasoning.title}
          labelId={reasoningLabelId}
          control={
            <Select
              value={resolveNativeChatReasoningDisplay(settings.nativeChatReasoningDisplay)}
              onValueChange={(value) =>
                updateSettings({
                  nativeChatReasoningDisplay: resolveNativeChatReasoningDisplay(value)
                })
              }
            >
              <SelectTrigger aria-labelledby={reasoningLabelId}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent align="end">
                {NATIVE_CHAT_REASONING_DISPLAYS.map((display) => (
                  <SelectItem key={display} value={display}>
                    {reasoningDisplayLabel(display, t)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          }
        />
      </SearchableSetting>
    </SettingsGroup>
  )
}
