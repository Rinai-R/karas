import type { Ref } from 'react'
import {
  ScrollView,
  View,
  type ScrollViewProps,
  type ViewStyle,
  type ScrollViewInstance
} from 'react-native'
import { themedStyleSheet, useThemedStyles } from '../../../../theme/themed-styles'
// Reverse anchoring gives scrollTop=0 at the tail and negative offsets above; disable browser anchoring because the list restores parked readers itself.
export function MobileNativeChatPageScroll({
  ref,
  children,
  contentContainerStyle,
  ...props
}: ScrollViewProps & { ref?: Ref<ScrollViewInstance> }) {
  const pageScroll = useThemedStyles(pageScrollSheet)
  return (
    <ScrollView
      ref={ref}
      {...props}
      showsVerticalScrollIndicator={false}
      style={pageScroll.endAnchored}
      contentContainerStyle={pageScroll.content}
    >
      <View style={contentContainerStyle}>{children}</View>
    </ScrollView>
  )
}

// RN Web passes these through to CSS. Keep drags inside the chat when the IME resizes it.
type EndAnchored = ViewStyle & { overflowAnchor: 'none'; overscrollBehaviorY: 'none' }

const pageScrollSheet = themedStyleSheet((colors) => {
  const endAnchored: EndAnchored = {
    flexDirection: 'column-reverse',
    overflowAnchor: 'none',
    overscrollBehaviorY: 'none',
    // Opaque scroller layer: some Android GPUs draw its transparent pixels black during selection (#36553).
    // Match the session card through the header, both scroll edges and the composer.
    backgroundColor: colors.bgBase
  }
  return {
    endAnchored,
    // A short chat still fills the screen from the top.
    content: { flexGrow: 1, flexShrink: 0 }
  }
})
