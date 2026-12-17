import { cn } from '@/lib/class-names'
import type { NativeChatDiffLine as DiffLine } from '../../../../../../shared/native-chat/tools/native-chat-diff'
import type { NativeChatEditFile } from '../../../../../../shared/native-chat/tools/native-chat-edit-model'

/** Uncolored rows of an edit, in the same box as the highlighted body: the loading, unhighlighted
 *  and crashed states all draw this, so swapping between them never changes the card's height. */
export function NativeChatPlainDiffBody({
  file,
  embedded = true
}: {
  file: NativeChatEditFile
  embedded?: boolean
}): React.JSX.Element {
  return (
    <div
      className={cn('overflow-auto scrollbar-sleek', embedded ? 'max-h-96' : 'ml-6 mt-1 max-h-72')}
    >
      <NativeChatDiffView
        embedded={embedded}
        lines={file.lines.map((line) =>
          line.kind === 'gap' ? { kind: 'meta', text: '⋯' } : { kind: line.kind, text: line.text }
        )}
      />
    </div>
  )
}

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
