import type { SettingsSearchEntry } from '../../search/settings-search'
import { translate } from '@/i18n/i18n'
import { translateSearchKeyword } from '../../search/settings-search-keywords'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { getMachineNameSearchKeywords } from '../../machine-identity/machine-name-search'

export const getRuntimeEnvironmentsSearchEntry = createLocalizedCatalog(
  (): SettingsSearchEntry => ({
    targetSectionId: 'default-runtime',
    title: translate(
      'auto.components.settings.runtime.environments.search.24cc0a2244',
      'Remote Karas servers'
    ),
    description: translate(
      'auto.components.settings.Settings.remoteServersDescription',
      'Work on another machine from here.'
    ),
    keywords: [
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.d198440ce3',
        'runtime'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.ebd5369acf',
        'environment'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.09568ccc65',
        'server',
        { aliases: ['servers', 'Remote Karas servers', 'remote servers', '服务器', '远程服务器'] }
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.d760866285',
        'client'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.5cd7dca3b8',
        'remote'
      ),
      ...translateSearchKeyword('settings.remoteControl.outbound', 'Control other devices'),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.45501ff2c3',
        'cloud'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.772e3b4753',
        'vm'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.c6e5a03aa0',
        'dev box'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.defaultHostKeyword',
        'default host'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.newProjectsKeyword',
        'new projects'
      ),
      // Retain the former setting name for existing users’ searches.
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.activeServerKeyword',
        'active server'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.managedServers.search.title',
        'Karas on your SSH hosts'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.installKeyword',
        'install server'
      ),
      // Retain the former section name for existing users’ searches.
      ...translateSearchKeyword(
        'auto.components.settings.managedServers.search.keywordFormerName',
        'managed servers'
      )
    ]
  })
)

export const getRuntimeSharingSearchEntry = createLocalizedCatalog((): SettingsSearchEntry => ({
  targetSectionId: 'share-computer',
  title: translate('auto.components.settings.serverList.shareTitle', 'Share this computer'),
  description: translate(
    'settings.remoteControl.inbound',
    'Allow other devices to control this device'
  ),
  keywords: [
    ...translateSearchKeyword(
      'auto.components.settings.runtime.environments.search.104f4d7dbd',
      'pairing',
      { aliases: ['配对', '配对码', '共享此电脑', '访问链接'] }
    ),
    ...translateSearchKeyword(
      'auto.components.settings.runtime.environments.search.81444c4102',
      'pairing url'
    ),
    ...translateSearchKeyword(
      'auto.components.settings.runtime.environments.search.f1575f1e09',
      'web client'
    ),
    ...translateSearchKeyword(
      'auto.components.settings.runtime.environments.search.shareComputerKeyword',
      'share this computer'
    ),
    ...translateSearchKeyword(
      'auto.components.settings.runtime.environments.search.accessLinkKeyword',
      'access link'
    ),
    ...getMachineNameSearchKeywords()
  ]
}))

export const getWebRuntimeEnvironmentsSearchEntry = createLocalizedCatalog(
  (): SettingsSearchEntry => ({
    targetSectionId: 'default-runtime',
    title: translate(
      'auto.components.settings.runtime.environments.search.24cc0a2244',
      'Remote Karas servers'
    ),
    description: translate(
      'auto.components.settings.runtime.environments.search.baec27aa8f',
      'Connect this browser to a saved Karas server.'
    ),
    keywords: [
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.d198440ce3',
        'runtime'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.ebd5369acf',
        'environment'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.09568ccc65',
        'server',
        { aliases: ['servers', 'Remote Karas servers', 'remote servers', '服务器', '远程服务器'] }
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.d760866285',
        'client'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.5cd7dca3b8',
        'remote'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.2bd988d041',
        'pairing code',
        { aliases: ['配对码'] }
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.45501ff2c3',
        'cloud'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.runtime.environments.search.772e3b4753',
        'vm'
      )
    ]
  })
)
