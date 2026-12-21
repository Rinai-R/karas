import { Renderer, type OpenUIError, type ParseResult } from '@openuidev/react-lang'
import { useContext, useState, type ReactNode } from 'react'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { useTranslate } from '@/i18n/use-translate'
import { useNativeChatDisclosure } from '../../messages/disclosure/native-chat-disclosure-store'
import { NativeChatMarkdownCodeBlockContext } from '../native-chat-markdown-code-block-context'
import type { OpenUiBlockProps } from './NativeChatOpenUiBlock'
import { OpenUiActions, useOpenUiSession } from './native-chat-openui-session'
import { isValidOpenUiRoot, openUiLibrary } from './openui-library'

type Validation = { source: string; valid: boolean; warning: boolean }

export default function NativeChatOpenUiRenderer(
  props: OpenUiBlockProps & { fallback: ReactNode; code: ReactNode }
) {
  const { source, streaming, messageId, blockLine, fallback, code } = props
  const t = useTranslate()
  const { rowKey } = useContext(NativeChatMarkdownCodeBlockContext)
  const { open: showSource, setOpen } = useNativeChatDisclosure(
    `openui-source:${rowKey ?? messageId}:${blockLine}`,
    false
  )
  const [parsed, setParsed] = useState<Validation>()
  const [reported, setReported] = useState<Validation>()
  function onParseResult(result: ParseResult | null) {
    if (streaming) {
      setParsed(undefined)
      return
    }
    const valid = Boolean(
      result?.root &&
      !result.meta.incomplete &&
      !result.meta.unresolved.length &&
      result.meta.errors.every((error) => error.severity === 'warning') &&
      isValidOpenUiRoot(result.root)
    )
    setParsed({ source, valid, warning: Boolean(result?.meta.errors.length) })
  }
  function onError(errors: OpenUIError[]) {
    setReported(
      errors.length
        ? {
            source,
            valid: errors.every((error) => error.severity === 'warning'),
            warning: true
          }
        : undefined
    )
  }
  const parse = !streaming && parsed?.source === source ? parsed : undefined
  const report = !streaming && reported?.source === source ? reported : undefined
  const invalid = parse?.valid === false || report?.valid === false
  const ready = !!parse?.valid && !invalid
  const { actions, capture, onAction } = useOpenUiSession(props, ready && !showSource)
  if (invalid) {
    return fallback
  }
  return (
    <>
      <div data-native-chat-find-skip className="mb-2 flex flex-wrap items-center gap-2">
        <ToggleGroup
          type="single"
          variant="segmented-pill"
          spacing={0.5}
          aria-label="OpenUI"
          value={showSource ? 'source' : 'preview'}
          onValueChange={(value) => value && setOpen(value === 'source')}
        >
          <ToggleGroupItem value="preview" data-karas-openui-view="preview">
            {t('components.settings.nativeChat.openUiPreview', 'Preview')}
          </ToggleGroupItem>
          <ToggleGroupItem value="source" data-karas-openui-view="source">
            {t('components.settings.nativeChat.openUiSource', 'Source')}
          </ToggleGroupItem>
        </ToggleGroup>
        {streaming && (
          <span role="status" className="text-xs text-muted-foreground">
            {t('components.settings.nativeChat.openUiGenerating', 'Generating')}
          </span>
        )}
        {(parse?.warning || report?.warning) && (
          <span role="status" className="text-xs text-muted-foreground">
            {t('components.settings.nativeChat.openUiWarning', 'Card has warnings')}
          </span>
        )}
      </div>
      <fieldset
        className="min-w-0"
        hidden={showSource}
        disabled={!ready || showSource}
        onClickCapture={capture}
        onSubmitCapture={capture}
      >
        <OpenUiActions value={actions}>
          <Renderer
            response={source}
            library={openUiLibrary}
            isStreaming={streaming}
            onParseResult={onParseResult}
            onError={onError}
            onAction={onAction}
            publishObservability={false}
          />
        </OpenUiActions>
      </fieldset>
      {showSource && code}
    </>
  )
}
