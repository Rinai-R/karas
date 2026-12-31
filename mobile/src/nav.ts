import { StackActions, createNavigationContainerRef } from '@react-navigation/native'
import type { NativeStackScreenProps } from '@react-navigation/native-stack'

export type Pages = {
  Root: undefined
  Chat: { computer: string; session: string }
  Bot: { computer: string; bot: string }
  BotSettings: { computer: string; bot: string }
  BotName: { computer: string; bot: string }
  BotPrompt: { computer: string; bot: string }
  NewBot: { computer: string }
  Topic: { computer: string; topic: string }
  /** `address` as `nameOfPage` gives it. */
  Page: { computer: string; session: string; address: string }
  Computer: { computer: string }
  Pair: undefined
}

export type PageProps<Name extends keyof Pages> = NativeStackScreenProps<Pages, Name>

export const nav = createNavigationContainerRef<Pages>()

/** Opens a page from anywhere, such as a sheet. From one conversation to another it is a page of its
 * own, to come back from. */
export function go<Name extends keyof Pages>(name: Name, params: Pages[Name]): void {
  if (!nav.isReady()) {
    return
  }
  const at = nav.getCurrentRoute()
  if (at?.name !== name || JSON.stringify(at.params) !== JSON.stringify(params)) {
    nav.dispatch(StackActions.push(name, params))
  }
}
