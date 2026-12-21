import { Component, lazy, Suspense, useMemo, type ReactNode } from 'react'
import { useTranslate } from '@/i18n/use-translate'
import { NativeChatCodeBlock } from '../code/NativeChatCodeBlock'
import { isSafeOpenUiProgram } from './openui-program'

const Renderer = lazy(() => import('./NativeChatOpenUiRenderer'))

export type OpenUiBlockProps = {
  source: string
  streaming: boolean
  messageId: string
  blockLine: number
}

// Retry a failed partial render on the next chunk without remounting successful renders.
class CardBoundary extends Component<
  { source: string; streaming: boolean; fallback: ReactNode; children: ReactNode },
  { failed: boolean; source: string; streaming: boolean }
> {
  state = { failed: false, source: this.props.source, streaming: this.props.streaming }

  static getDerivedStateFromError() {
    return { failed: true }
  }

  static getDerivedStateFromProps(
    { source, streaming }: { source: string; streaming: boolean },
    previous: { source: string; streaming: boolean }
  ) {
    return previous.source === source && previous.streaming === streaming
      ? null
      : { failed: false, source, streaming }
  }

  render() {
    return this.state.failed ? this.props.fallback : this.props.children
  }
}

export function NativeChatOpenUiBlock({
  closed,
  ...props
}: OpenUiBlockProps & { closed: boolean }) {
  const t = useTranslate()
  const { source, streaming, blockLine } = props
  const safe = useMemo(
    () => (streaming || closed) && isSafeOpenUiProgram(source, streaming),
    [closed, source, streaming]
  )
  const code = (
    <NativeChatCodeBlock language="openui" sourceLine={blockLine} plain>
      {source}
    </NativeChatCodeBlock>
  )
  const generating = (
    <div role="status" className="text-xs text-muted-foreground">
      {t('components.settings.nativeChat.openUiGenerating', 'Generating')}
    </div>
  )
  const fallback = streaming ? (
    generating
  ) : (
    <>
      <div role="status" className="text-xs text-muted-foreground">
        {t('components.settings.nativeChat.openUiError', 'Unable to display card')}
        {closed && !safe && (
          <div>
            {t(
              'components.settings.nativeChat.openUiInvalid',
              'Unsupported syntax or card limit exceeded'
            )}
          </div>
        )}
      </div>
      {code}
    </>
  )
  return (
    <div data-karas-openui="" className="my-3 min-w-0 max-w-full text-chat-foreground">
      {safe ? (
        <CardBoundary source={source} streaming={streaming} fallback={fallback}>
          <Suspense fallback={generating}>
            <Renderer {...props} fallback={fallback} code={code} />
          </Suspense>
        </CardBoundary>
      ) : (
        fallback
      )}
    </div>
  )
}
