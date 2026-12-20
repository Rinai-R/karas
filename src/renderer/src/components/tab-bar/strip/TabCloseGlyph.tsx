import { Pin, X } from 'lucide-react'

/** Keep the pin visible while reading the title. Only targeting Close reveals the cross. */
export function TabCloseGlyph({ isPinned }: { isPinned: boolean }): React.JSX.Element {
  if (!isPinned) {
    return <X className="w-3 h-3" />
  }
  return (
    <>
      <Pin className="size-3 [button:hover>&]:hidden [button:focus-visible>&]:hidden" />
      <X className="hidden size-3 [button:hover>&]:block [button:focus-visible>&]:block" />
    </>
  )
}
