import { useEffect } from 'react'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { AgentDashboardDrawer } from '@/components/dashboard/AgentDashboardDrawer'
import { appStoreActions } from '@/store/actions'

type AgentDashboardSidebarHostProps = {
  sidebarOpen: boolean
  leftSidebarStyle?: React.CSSProperties
  statusBarVisible: boolean
}

export default function AgentDashboardSidebarHost({
  sidebarOpen,
  leftSidebarStyle,
  statusBarVisible
}: AgentDashboardSidebarHostProps): React.JSX.Element | null {
  const drawerOpen = useAppStoreKey('agentDashboardDrawerOpen')
  const setDrawerOpen = appStoreActions.setAgentDashboardDrawerOpen

  useEffect(() => {
    if (!sidebarOpen && drawerOpen) {
      setDrawerOpen(false)
    }
  }, [drawerOpen, setDrawerOpen, sidebarOpen])

  return sidebarOpen ? (
    <AgentDashboardDrawer leftSidebarStyle={leftSidebarStyle} statusBarVisible={statusBarVisible} />
  ) : null
}
