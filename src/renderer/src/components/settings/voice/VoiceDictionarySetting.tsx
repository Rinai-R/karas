import { ChevronRight } from 'lucide-react'
import type { VoiceSettings } from '../../../../../shared/speech/speech-types'
import { useTranslate } from '@/i18n/use-translate'
import { Button } from '../../ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger
} from '../../ui/dialog'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { VoiceVocabularySetting } from './VoiceVocabularySetting'

export function VoiceDictionarySetting({
  voiceSettings,
  onUpdateVoiceSettings
}: {
  voiceSettings: VoiceSettings
  onUpdateVoiceSettings: (updates: Partial<VoiceSettings>) => void
}): React.JSX.Element {
  const t = useTranslate()
  const label = t('settings.pages.voice.dictionary', 'Personal dictionary')
  return (
    <SettingsRow
      label={label}
      description={t(
        'settings.pages.voice.dictionaryDescription',
        'Help recognize names and technical terms.'
      )}
      control={
        <Dialog>
          <DialogTrigger asChild>
            <Button
              variant="ghost-muted"
              size="sm"
              aria-label={t('settings.pages.voice.editDictionary', 'Edit personal dictionary')}
              disabled={!voiceSettings.enabled}
            >
              {t('settings.bots.edit', 'Edit')}
              <ChevronRight />
            </Button>
          </DialogTrigger>
          <DialogContent size="form">
            <DialogHeader>
              <DialogTitle>{label}</DialogTitle>
              <DialogDescription>
                {t(
                  'components.settings.voice.vocabulary.description',
                  'Names and code terms to spell your way. Add what the model mishears it as, if it keeps getting it wrong.'
                )}
              </DialogDescription>
            </DialogHeader>
            <VoiceVocabularySetting
              voiceSettings={voiceSettings}
              onUpdateVoiceSettings={onUpdateVoiceSettings}
            />
            <DialogFooter showCloseButton />
          </DialogContent>
        </Dialog>
      }
    />
  )
}
