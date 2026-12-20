import { createContext, useContext, type Context, type RefObject } from 'react'
import type { HostInstance } from 'react-native'

const EMPTY_GLASS_TARGET: RefObject<HostInstance | null> = { current: null }

/** Ref to the GlassTarget behind a chat screen, so floating header capsules and composer refract it. */
export const ChatGlassTargetContext: Context<RefObject<HostInstance | null>> =
  createContext(EMPTY_GLASS_TARGET)

export function useChatGlassTarget(): RefObject<HostInstance | null> {
  return useContext(ChatGlassTargetContext)
}
