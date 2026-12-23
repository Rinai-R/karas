import { useRouter } from 'expo-router'
import { useEffect, useRef, type ReactNode } from 'react'
import { Keyboard, StyleSheet, View, type HostInstance } from 'react-native'
import { GestureHandlerRootView } from 'react-native-gesture-handler'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { GlassTarget } from '../../../modules/karas-glass/src'
import { useHostClient } from '../../transport/connection/host-client-hooks'
import { useKeyboardOcclusion } from '../../platform/keyboard/keyboard-occlusion'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { spacing } from '../../theme/mobile-theme'
import { leaveHostRoute } from '../../host-route-exit'
import { HOME_TABS, homeDockBottom, requestHomeTab } from './home-tabs'
import { BAR_HEIGHT, dockStyles, MobileHomeTabBar } from './MobileHomeTabBar'

/** A pushed chat covers Home. Keep its escape route outside the host's compatibility gate. */
export function HostSessionFrame({
  hostId,
  pathname,
  children
}: {
  hostId?: string
  pathname: string
  children: ReactNode
}) {
  // A host document can open a conversation without pushing a native session route.
  const session = /^\/h\/[^/]+(?:\/?$|\/(session|group)\/)/.test(pathname)
  const { state } = useHostClient(session ? hostId : undefined, { passive: true })
  const show = session && !!hostId && state !== 'connected'
  const target = useRef<HostInstance>(null)
  const router = useRouter()
  const colors = useMobileColors()
  // Older host pages may keep a WebView field focused after the transport drops.
  const bottom = homeDockBottom(useSafeAreaInsets().bottom, useKeyboardOcclusion())
  useEffect(() => {
    if (show) {
      Keyboard.dismiss()
    }
  }, [show])
  return (
    <View style={styles.fill}>
      {children}
      {show ? (
        <View style={{ height: BAR_HEIGHT + bottom + spacing.sm }}>
          <GlassTarget
            ref={target}
            style={[StyleSheet.absoluteFill, { backgroundColor: colors.backdropBottom }]}
            pointerEvents="none"
          />
          <View style={[dockStyles.dock, { bottom }]}>
            <GestureHandlerRootView style={dockStyles.row}>
              <MobileHomeTabBar
                glassTarget={target}
                tabs={HOME_TABS}
                active="bots"
                botsBadge={0}
                onSelect={(tab) => {
                  requestHomeTab(tab)
                  leaveHostRoute(router)
                }}
              />
            </GestureHandlerRootView>
          </View>
        </View>
      ) : null}
    </View>
  )
}

const styles = StyleSheet.create({ fill: { flex: 1 } })
