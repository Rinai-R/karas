// The person's own message bubble, for their prompts and anything else they said in the chat.
import { useState } from 'react'
import { cn } from '@/lib/class-names'
import '../../motion/native-chat-motion.css'

const FRESH_BUBBLE_WINDOW_MS = 2500

export function NativeChatUserBubble({
  rise = false,
  timestamp,
  className,
  children
}: {
  rise?: boolean
  timestamp?: number | null
  className?: string
  children: React.ReactNode
}): React.JSX.Element {
  const [playRise] = useState(
    () => rise || (timestamp != null && Date.now() - timestamp < FRESH_BUBBLE_WINDOW_MS)
  )
  return (
    <div
      data-nc-motion={playRise ? 'bubble-rise' : undefined}
      className={cn(
        'min-w-0 max-w-[82%] rounded-2xl rounded-br-md border border-chat-user-border bg-chat-user-surface px-4 py-3 text-sm text-chat-foreground-strong',
        className
      )}
    >
      {children}
    </div>
  )
}
