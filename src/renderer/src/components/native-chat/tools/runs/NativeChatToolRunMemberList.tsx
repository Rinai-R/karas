import { useCallback, useMemo } from 'react'
import {
  isToolCallBlock,
  type NativeChatBlock,
  type NativeChatToolCallBlock
} from '../../../../../../shared/native-chat/native-chat-types'
import { NativeChatDiffCard } from '../diffs/NativeChatDiffCard'
import { NativeChatTaskList } from '../tasks/NativeChatTaskList'
import { NativeChatToolLine } from '../lines/NativeChatToolLine'
import type { NativeChatDiffReveal } from '../../../../../../shared/native-chat/tools/native-chat-turn-diffs'
import type { NativeChatToolRunAsides } from './NativeChatToolRun'
import { buildNativeChatToolRunRows, type NativeChatToolRunRow } from './native-chat-tool-run-rows'
import { NativeChatToolRunMembers } from './NativeChatToolRunMembers'
import {
  drawsNativeChatToolFlowCards,
  nativeChatToolFlowCardOpen,
  type NativeChatToolFlowMode
} from '../flow/native-chat-tool-flow-mode'

/** Mount only while expanded so collapsed runs avoid member pairing and diff work. */
export function NativeChatToolRunMemberList({
  blocks,
  headerBlocks,
  previousTodoWrite,
  previousUpdatePlan,
  revealedDiff,
  onRevealDiff,
  disclosureId,
  asides,
  flowMode,
  flowOpenCalls = 0,
  bare = false
}: {
  /** Every tool block of the run; `headerBlocks` is those minus its asks. */
  blocks: NativeChatBlock[]
  headerBlocks: NativeChatBlock[]
  /** Rows the transcript draws among the calls, such as the thoughts between them. */
  asides?: NativeChatToolRunAsides
  previousTodoWrite?: NativeChatToolCallBlock
  previousUpdatePlan?: NativeChatToolCallBlock
  revealedDiff?: NativeChatDiffReveal
  onRevealDiff?: (element: HTMLElement) => void
  disclosureId?: string
  flowMode?: NativeChatToolFlowMode
  /** In tool flow's recent mode: how many of the run's last calls start open. */
  flowOpenCalls?: number
  bare?: boolean
}): React.JSX.Element {
  const inFlow = drawsNativeChatToolFlowCards(flowMode)
  // One flat keyed row list with or without asides, so a row gaining its first never remounts a line.
  const rows = useMemo(
    () =>
      buildNativeChatToolRunRows({
        blocks,
        headerBlocks,
        asides,
        previousTodoWrite,
        previousUpdatePlan
      }),
    [asides, blocks, headerBlocks, previousTodoWrite, previousUpdatePlan]
  )
  // The calls before each block, counted over the whole run as the transcript counts recent calls.
  const callOrdinals = useMemo(() => {
    const ordinals = new Map<NativeChatBlock, number>()
    if (flowMode !== 'recent') {
      return { ordinals, callCount: 0 }
    }
    let callCount = 0
    for (const block of blocks) {
      ordinals.set(block, callCount)
      if (isToolCallBlock(block)) {
        callCount += 1
      }
    }
    return { ordinals, callCount }
  }, [blocks, flowMode])
  const cardOpen = useCallback(
    (block: NativeChatBlock): boolean =>
      inFlow &&
      nativeChatToolFlowCardOpen(flowMode, block, {
        ordinal: callOrdinals.ordinals.get(block) ?? 0,
        callCount: callOrdinals.callCount,
        openCalls: flowOpenCalls
      }),
    [callOrdinals, flowMode, flowOpenCalls, inFlow]
  )

  const renderRow = useCallback(
    (row: NativeChatToolRunRow): React.ReactNode => {
      switch (row.kind) {
        case 'aside':
          return row.element
        case 'tasks':
          return (
            <NativeChatTaskList
              {...row.taskList}
              disclosureKey={
                disclosureId === undefined ? undefined : `tasks:${disclosureId}:${row.key}`
              }
            />
          )
        case 'edit': {
          const cards = row.files.map((file, fileIndex) => (
            <NativeChatDiffCard
              key={`${row.editKey}:${fileIndex}`}
              file={file}
              flowMode={flowMode}
              initialOpen={cardOpen(row.block)}
              revealSignal={
                revealedDiff?.editKey === row.editKey && revealedDiff.fileIndex === fileIndex
                  ? revealedDiff.requestId
                  : undefined
              }
              onReveal={onRevealDiff}
              disclosureKey={
                disclosureId === undefined
                  ? undefined
                  : `diff:${disclosureId}:${row.editKey}:${fileIndex}`
              }
            />
          ))
          return inFlow && row.files.length > 1 ? (
            <div className="flex flex-col gap-0.5">{cards}</div>
          ) : (
            cards
          )
        }
        case 'line':
          return (
            <NativeChatToolLine
              block={row.block}
              result={row.result}
              flowMode={flowMode}
              initialOpen={cardOpen(row.block)}
              disclosureKey={
                disclosureId === undefined ? undefined : `line:${disclosureId}:${row.lineIdentity}`
              }
            />
          )
      }
    },
    [cardOpen, disclosureId, flowMode, inFlow, onRevealDiff, revealedDiff]
  )

  return (
    <NativeChatToolRunMembers
      rows={rows}
      renderRow={renderRow}
      measurementKey={disclosureId}
      revealRowKey={revealedDiff ? `edit:${revealedDiff.editKey}` : undefined}
      bare={bare}
    />
  )
}
