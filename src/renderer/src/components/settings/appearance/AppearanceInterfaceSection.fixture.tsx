import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import { defineFixture } from '../../../component-fixtures/component-fixture'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { AppearanceInterfaceSection } from './AppearanceInterfaceSection'

const settings = getDefaultSettings('/home/fixture')

export const languageMenu = defineFixture({
  width: 800,
  render: () => (
    <SettingsGroup>
      <AppearanceInterfaceSection
        settings={settings}
        updateSettings={() => {}}
        applyTheme={() => {}}
        appIcon={{
          options: ['classic', 'white', 'watercolor', 'sunset'],
          selected: 'classic',
          select: () => {},
          customPreviewUrl: null,
          importCustom: async () => {},
          removeCustom: async () => {}
        }}
      />
    </SettingsGroup>
  ),
  interact: (frame) => {
    frame.querySelector<HTMLButtonElement>('button[aria-label="Language"]')?.click()
  }
})
