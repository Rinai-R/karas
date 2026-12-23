import { ShortcutKeyCombo } from '@/components/ui/ShortcutKeyCombo'
import { useShortcutKeyDetails } from '@/lib/keyboard/useShortcutLabel'
import { useTranslate } from '@/i18n/use-translate'
import { appStoreActions } from '@/store/actions'
import { Button } from '../../ui/button'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { getSettingsTitleTargetId } from '../section-layout/settings-target-highlight'

export function VoiceShortcutSetting(): React.JSX.Element {
  const t = useTranslate()
  const { keys, doubleTap } = useShortcutKeyDetails('voice.dictation')
  return (
    <SettingsRow
      label={t('components.settings.voice.input.shortcut', 'Shortcut')}
      control={
        <div className="flex items-center gap-2">
          <ShortcutKeyCombo keys={keys} doubleTap={doubleTap} />
          <Button
            variant="ghost"
            size="xs"
            onClick={() =>
              appStoreActions.openSettingsTarget({
                pane: 'shortcuts',
                repoId: null,
                sectionId: getSettingsTitleTargetId(
                  t('keybindings.title.voiceDictation', 'Dictation')
                )
              })
            }
          >
            {t('components.settings.voice.input.changeShortcut', 'Change')}
          </Button>
        </div>
      }
    />
  )
}
