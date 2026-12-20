import type { ReactNode } from 'react'

// The enclosing native stack owns the dock, including while a cached page is offline.
export function HostSessionFrame({
  children
}: {
  children: ReactNode
  hostId?: string
  pathname: string
}) {
  return children
}
