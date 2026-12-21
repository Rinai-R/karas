import { createContext } from 'react'

/** Only the uncovered main transcript can route a card to its own composer. */
export const NativeChatOpenUiSessionId = createContext<string | null>(null)
