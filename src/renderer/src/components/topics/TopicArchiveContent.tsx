import type { JSX } from 'react'
import Markdown from 'react-markdown'

export function TopicArchiveContent({ markdown }: { markdown: string }): JSX.Element {
  return (
    <div className="space-y-1 select-text [overflow-wrap:anywhere] [&_h1]:font-semibold [&_h2]:mt-2 [&_h2]:text-2xs [&_h2]:font-semibold [&_h2]:tracking-wider [&_h2]:text-muted-foreground [&_h2]:uppercase [&_ul]:list-disc [&_ul]:pl-4">
      <Markdown allowedElements={['h1', 'h2', 'p', 'ul', 'li']} skipHtml>
        {markdown}
      </Markdown>
    </div>
  )
}
