import { memo, type CSSProperties } from 'react'
import { useHighlightedSyntax } from '@/lib/syntax-highlighting/use-highlighted-syntax'
import type { SyntaxLine } from '@/lib/syntax-highlighting/incremental-syntax-tokenizer'
import { SYNTAX_FONT_STYLE, type SyntaxToken } from '@/lib/syntax-highlighting/syntax-highlighter'

function tokenStyle(token: SyntaxToken, shell: boolean): CSSProperties {
  const color =
    shell && /^--?[a-zA-Z][\w-]*$/.test(token.content)
      ? `var(--chat-shell-option, ${token.color ?? 'inherit'})`
      : token.color
  const style: CSSProperties = color ? { color } : {}
  const { fontStyle } = token
  if (fontStyle) {
    if (fontStyle & SYNTAX_FONT_STYLE.italic) {
      style.fontStyle = 'italic'
    }
    if (fontStyle & SYNTAX_FONT_STYLE.bold) {
      style.fontWeight = 'bold'
    }
    const underline = Boolean(fontStyle & SYNTAX_FONT_STYLE.underline)
    const strikethrough = Boolean(fontStyle & SYNTAX_FONT_STYLE.strikethrough)
    if (underline || strikethrough) {
      style.textDecorationLine =
        underline && strikethrough
          ? 'underline line-through'
          : underline
            ? 'underline'
            : 'line-through'
    }
  }
  return style
}

const HighlightedLine = memo(function HighlightedLine({
  line,
  shell
}: {
  line: SyntaxLine
  shell: boolean
}) {
  return (
    <>
      {line.tokens.map((token) =>
        token.content.trim() && (token.color || token.fontStyle) ? (
          <span key={token.offset} style={tokenStyle(token, shell)}>
            {token.content}
          </span>
        ) : (
          token.content
        )
      )}
      {line.ending}
    </>
  )
})

/** Colors `code` in place; its text is unchanged, so layout and copy match the plain fallback. */
export const NativeChatHighlightedCode = memo(function NativeChatHighlightedCode({
  code,
  language,
  streaming = false
}: {
  code: string
  language: string
  streaming?: boolean
}): React.ReactNode {
  const progress = useHighlightedSyntax(code, language, streaming)
  const shell = /^(?:shellscript|bash|sh|zsh|shell)$/i.test(language)
  if (!progress) {
    return code
  }
  return (
    <>
      {progress.lines.map((line) => (
        <HighlightedLine key={line.start} line={line} shell={shell} />
      ))}
      {code.slice(progress.highlightedLength)}
    </>
  )
})
