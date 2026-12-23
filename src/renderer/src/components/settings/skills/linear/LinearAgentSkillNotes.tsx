import { getLinearGuideNotes } from './linear-agent-skill-guide-content'
import { useTranslate } from '@/i18n/use-translate'
import { SettingsRow } from '../../form-controls/SettingsFormControls'
import { SettingsIconRow } from '../../form-controls/SettingsIconRow'
import { SettingsGroup } from '../../section-layout/SettingsGroup'

export function LinearAgentSkillNotes(): React.JSX.Element {
  const t = useTranslate()
  const notes = getLinearGuideNotes(t)

  return (
    <SettingsGroup
      title={t('auto.components.settings.LinearAgentSkillGuide.notesTitle', 'Good to know')}
      description={t(
        'auto.components.settings.LinearAgentSkillGuide.notesIntro',
        'Quick reminders once Linear is connected and the skill is installed.'
      )}
    >
      {notes.map((note) => {
        const Icon = note.icon
        return (
          <SettingsIconRow key={note.id} icon={<Icon className="size-4" />}>
            <SettingsRow label={note.title} description={note.body} control={null} />
          </SettingsIconRow>
        )
      })}
    </SettingsGroup>
  )
}
