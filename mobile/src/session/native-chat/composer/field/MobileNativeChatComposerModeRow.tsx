import type { ReactNode, RefObject } from 'react'
import { View, type TextInputInstance } from 'react-native'
import Animated from 'react-native-reanimated'
import { useKeyboardPersistingTaps } from '../../../../platform/keyboard/keyboard-persisting-taps'
import {
  MobileNativeChatSessionOptionPickers,
  type MobileNativeChatSessionOptionPickersProps
} from '../../input/session-options/MobileNativeChatSessionOptionPickers'
import type { MobileNativeChatComposerLayout } from './use-mobile-native-chat-composer-layout'
import { MobileNativeChatComposerPlanChip } from '../commands/MobileNativeChatComposerPlanChip'
import type { MobileNativeChatContext } from '../commands/MobileNativeChatContextUsage'
import { mobileNativeChatComposerStylesSheet as stylesSheet } from './mobile-native-chat-composer-styles'
import { useThemedStyles } from '../../../../theme/themed-styles'

/** The chat settings button and active mode chips beside the attachment button. */
export function MobileNativeChatComposerModeRow({
  fade,
  roomReplies,
  sessionOptions,
  title,
  context,
  sendInFlight,
  picker,
  fieldRef,
  goalChip
}: {
  fade: object | null
  roomReplies: ReactNode
  sessionOptions: MobileNativeChatSessionOptionPickersProps | null | undefined
  title: string | undefined
  context: MobileNativeChatContext
  sendInFlight: boolean
  picker: MobileNativeChatComposerLayout['picker']
  fieldRef: RefObject<TextInputInstance | null>
  goalChip: ReactNode
}): React.JSX.Element {
  const styles = useThemedStyles(stylesSheet)
  const keepsFocus = useKeyboardPersistingTaps('handled')
  return (
    <Animated.View style={[styles.leadingExtras, fade]}>
      <View ref={keepsFocus} style={styles.leadingExtrasRow}>
        {roomReplies}
        {sessionOptions ? (
          <MobileNativeChatSessionOptionPickers
            {...sessionOptions}
            title={title}
            context={context}
            sendInFlight={sendInFlight}
            {...picker}
          />
        ) : null}
        <MobileNativeChatComposerPlanChip options={sessionOptions} inputRef={fieldRef} />
        {goalChip}
      </View>
    </Animated.View>
  )
}
