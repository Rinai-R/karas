import { Plus } from 'lucide-react-native'
import { Text, View } from 'react-native'
import { IconWell, LIST_WELL_INSET } from '../components/icons/IconWell'
import { ListGroup, ListRow, SectionHeader } from '../components/list/ListGroup'
import type { HostCatalogEntry } from '../host-catalog/host-profile'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { classifyHomeHostConnection } from './home-host-connection-projection'
import { MobileHomeDesktopRow } from './MobileHomeDesktopRow'
import type { MobileHomeData } from './use-mobile-home-data'

export function MobileHomeHostList(props: {
  data: MobileHomeData
  onOpen: (host: HostCatalogEntry) => void
  onOpenActions: (host: HostCatalogEntry) => void
  onPairDesktop: () => void
}) {
  const { data } = props
  const t = useMobileTranslation()
  const styles = useThemedStyles(stylesSheet)
  const online: HostCatalogEntry[] = []
  const offline: HostCatalogEntry[] = []
  for (const host of data.sortedHostCatalog) {
    if (host.credentialStatus === 'ready' && data.hostStates[host.id] === 'connected') {
      online.push(host)
    } else {
      offline.push(host)
    }
  }

  const renderHost = (host: HostCatalogEntry) => {
    const { state, verdict } = classifyHomeHostConnection(host, data, t)
    return (
      <MobileHomeDesktopRow
        key={host.id}
        host={host}
        state={state}
        verdict={verdict}
        path={data.hostConnections[host.id]?.path}
        lastConnected={data.hostLastConnected[host.id] ?? host.lastConnected}
        worktreeInfo={data.worktreeInfo[host.id]}
        needsYou={data.needsYouByHost[host.id] ?? 0}
        onPress={() => props.onOpen(host)}
        onLongPress={() => props.onOpenActions(host)}
      />
    )
  }

  return (
    <>
      <SectionHeader first title={t('connection.connectionHealth.connected', 'Connected')} />
      <ListGroup separatorInset={LIST_WELL_INSET}>
        {online.length > 0 ? (
          online.map(renderHost)
        ) : (
          <Text style={styles.empty}>{t('home.computers.noneOnline', 'No computers online')}</Text>
        )}
      </ListGroup>
      {offline.length > 0 ? (
        <>
          <SectionHeader title={t('home.computers.offline', 'Offline')} />
          <ListGroup separatorInset={LIST_WELL_INSET}>{offline.map(renderHost)}</ListGroup>
        </>
      ) : null}
      <ListGroup style={styles.add}>
        <ListRow
          title={t('home.addComputer.title', 'Add computer')}
          leading={<IconWell icon={Plus} />}
          navigates
          emphasis="content"
          onPress={props.onPairDesktop}
        />
      </ListGroup>
      <View style={styles.footer}>
        <Text style={styles.note}>
          {t(
            'home.computers.routing',
            'Karas connects directly over Wi-Fi or Tailscale. If a direct connection fails, it can use a relay when your computer has one configured.'
          )}
        </Text>
      </View>
    </>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  empty: { ...type.footnote, color: colors.textSecondary, padding: spacing.lg },
  add: { marginTop: spacing.lgx },
  footer: { marginTop: spacing.lgx, paddingHorizontal: spacing.xsm },
  note: { ...type.meta, lineHeight: 21, color: colors.textSecondary }
}))
