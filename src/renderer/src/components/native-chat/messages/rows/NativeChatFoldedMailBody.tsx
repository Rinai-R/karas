import { NativeChatExpandable } from '../disclosure/NativeChatExpandable'
import { NativeChatMarkdown } from '../../markdown/NativeChatMarkdown'
import { NativeChatCodeBlock } from '../../markdown/code/NativeChatCodeBlock'

type NativeChatFoldedMailBodyProps = {
  messageId: string
  body: string
  open: boolean
}

export function NativeChatFoldedMailBody({
  messageId,
  body,
  open
}: NativeChatFoldedMailBodyProps): React.JSX.Element {
  return (
    <NativeChatExpandable open={open}>
      <div className="mt-0.5 mb-1 ml-6 rounded-md bg-foreground/[0.035] px-2 py-1.5 text-sm dark:bg-foreground/[0.045]">
        <NativeChatMarkdown
          rowKey={`${messageId}:body`}
          content={body}
          variant="document"
          className="text-sm"
          renderCodeBlock={NativeChatCodeBlock}
        />
      </div>
    </NativeChatExpandable>
  )
}
