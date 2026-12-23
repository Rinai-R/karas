import { defineFixture } from '../../../component-fixtures/component-fixture'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { TerminalInteractionSection } from './TerminalInteractionSection'

const settings = getDefaultSettings('/home/fixture')

export const defaults = defineFixture({
  width: 720,
  render: () => (
    <SettingsGroup>
      <TerminalInteractionSection settings={settings} updateSettings={() => {}} searchQuery="" />
    </SettingsGroup>
  )
})

export const scrollOnInputOff = defineFixture({
  width: 720,
  render: () => (
    <SettingsGroup>
      <TerminalInteractionSection
        settings={{ ...settings, terminalScrollOnUserInput: false }}
        updateSettings={() => {}}
        searchQuery=""
      />
    </SettingsGroup>
  )
})
