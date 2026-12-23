import { cn } from '@/lib/class-names'

export type IntegrationStatusTone = 'connected' | 'attention' | 'neutral'

const DOT_CLASSES: Record<IntegrationStatusTone, string> = {
  connected: 'bg-emerald-500',
  attention: 'bg-amber-500',
  neutral: 'bg-muted-foreground/60'
}

export function IntegrationStatusPill({
  tone,
  children
}: {
  tone: IntegrationStatusTone
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <span className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
      <span aria-hidden className={cn('size-1.5 shrink-0 rounded-full', DOT_CLASSES[tone])} />
      {children}
    </span>
  )
}
