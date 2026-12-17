import { cn } from '@/lib/class-names'
import type { NativeChatDiffLine as DiffLine } from '../../../../../../shared/native-chat/tools/native-chat-diff'

export function NativeChatDiffView({
  lines,
  embedded = false
}: {
  lines: DiffLine[]
  embedded?: boolean
}): React.JSX.Element {
  return (
    <div
      data-native-chat-code-content
      className={cn(
        'overflow-x-auto py-1 font-mono text-chat-code leading-relaxed text-chat-foreground scrollbar-sleek',
        !embedded && 'rounded-lg border border-chat-code-border bg-chat-code-surface'
      )}
    >
      <div className="min-w-full w-max">
        {lines.map((line, i) => (
          <div
            key={i}
            className={cn(
              'flex whitespace-pre pr-3',
              line.kind === 'add' && 'bg-[var(--diff-added-background)] text-chat-diff-added',
              line.kind === 'del' && 'bg-[var(--diff-removed-background)] text-chat-diff-removed',
              line.kind === 'meta' && 'text-chat-foreground-faint',
              line.kind === 'context' && 'text-chat-foreground'
            )}
          >
            <span aria-hidden="true" className="inline-block w-5 shrink-0 select-none text-center">
              {line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : ' '}
            </span>
            <span>{line.text}</span>
          </div>
        ))}
      </div>
    </div>
  )
}
