import { useContext, useMemo } from 'react'
import type { Root } from 'mdast'
import type { CommentMarkdownExtension } from '@/components/comment-markdown/CommentMarkdown'
import { MARKDOWN_CLOSING_FENCE } from '@/components/comment-markdown/comment-markdown-code-fence'
import { CommentMarkdownBlockLineContext } from '@/components/comment-markdown/comment-markdown-code-renderers'
import { createNonSecureContextUuid } from '../../../../../../shared/identifiers/non-secure-context-uuid'
import {
  createDocumentCommentMarkdownComponents,
  type CommentMarkdownLinkClickHandler,
  type DocumentCodeBlockRenderer
} from '@/components/comment-markdown/comment-markdown-element-renderers'
import { useAppStoreKeyWhen } from '@/store/use-app-store-keys'
import { NativeChatCodeBlock } from '../code/NativeChatCodeBlock'
import { NativeChatMarkdownCodeBlockContext } from '../native-chat-markdown-code-block-context'
import { NativeChatOpenUiBlock } from './NativeChatOpenUiBlock'

const MARKER = 'dataKarasOpenUiFence'
const SOURCE = 'dataKarasOpenUiSource'

function openUiExtension(
  messageId: string,
  CodeBlock: DocumentCodeBlockRenderer,
  onLinkClick: CommentMarkdownLinkClickHandler | undefined,
  renderImages: boolean
): CommentMarkdownExtension {
  const nonce = createNonSecureContextUuid()
  const Pre = createDocumentCommentMarkdownComponents(onLinkClick, CodeBlock, renderImages).pre
  function remarkOpenUi() {
    return (tree: Root) => {
      for (const node of tree.children) {
        if (node.type !== 'code' || node.lang !== 'openui' || node.meta) {
          continue
        }
        // Preserve the authored value before mdast-to-hast adds its own final line break.
        node.data ??= {}
        node.data.hProperties = {
          ...node.data.hProperties,
          [MARKER]: nonce,
          [SOURCE]: node.value
        }
      }
    }
  }
  return {
    remarkPlugins: [remarkOpenUi],
    sanitizeAttributes: { code: [MARKER, SOURCE] },
    components: {
      pre: function OpenUiPre(props) {
        const { growing, rowKey } = useContext(NativeChatMarkdownCodeBlockContext)
        const blockStart = useContext(CommentMarkdownBlockLineContext)
        const localLine = props.node?.position?.start.line
        const child = props.node?.children[0]
        const code = child?.type === 'element' && child.tagName === 'code' ? child.properties : null
        const source = code?.[SOURCE]
        if (code?.[MARKER] !== nonce || typeof source !== 'string' || localLine === undefined) {
          return typeof Pre === 'function' ? <Pre {...props} /> : <pre>{props.children}</pre>
        }
        const blockLine = blockStart + localLine - 1
        // Only settled Markdown is guaranteed to have the authored closing fence, including at EOF.
        return (
          <NativeChatOpenUiBlock
            key={`${rowKey ?? messageId}:${blockLine}`}
            messageId={messageId}
            blockLine={blockLine}
            source={source}
            streaming={growing}
            closed={!growing && code[MARKDOWN_CLOSING_FENCE] === 'true'}
          />
        )
      }
    }
  }
}

export function useNativeChatOpenUiExtension(
  base: CommentMarkdownExtension,
  messageId: string | undefined,
  renderCodeBlock: DocumentCodeBlockRenderer | undefined,
  onLinkClick: CommentMarkdownLinkClickHandler | undefined,
  renderImages: boolean
) {
  const enabled = useAppStoreKeyWhen(
    Boolean(messageId),
    'settings',
    (settings) => settings?.nativeChatOpenUi === true,
    false
  )
  const renderer = renderCodeBlock ?? NativeChatCodeBlock
  const openUi = useMemo(
    () =>
      enabled && messageId ? openUiExtension(messageId, renderer, onLinkClick, renderImages) : null,
    [enabled, messageId, renderer, onLinkClick, renderImages]
  )
  return useMemo(() => {
    if (!openUi) {
      return { extension: base, renderCodeBlock }
    }
    return {
      renderCodeBlock: renderer,
      extension: {
        ...base,
        remarkPlugins: [...base.remarkPlugins, ...openUi.remarkPlugins],
        sanitizeAttributes: {
          ...base.sanitizeAttributes,
          code: [...(base.sanitizeAttributes.code ?? []), MARKER, SOURCE]
        },
        components: { ...base.components, ...openUi.components }
      }
    }
  }, [base, openUi, renderCodeBlock, renderer])
}
