// The chips under a Needs you row, from the title's start to the trailing edge, plus the bound
// consent context (reason, path, command/detail) rendered directly above approval chips.
import { useState } from 'react'
import { Pressable, Text, View } from 'react-native'
import { ChevronDown } from 'lucide-react-native'
import { approvalBlockedPathToShow } from '../../../../src/shared/agent-session/requests/prompts/agent-session-approval-blocked-path'
import { approvalDetailPreview } from '../../../../src/shared/agent-session/requests/prompts/agent-session-approval-detail-preview'
import { readShellApprovalDetail } from '../../../../src/shared/agent-session/requests/prompts/agent-session-approval-shell-detail'
import { MotionPressable } from '../../components/MotionPressable'
import { triggerSelection } from '../../platform/haptics/haptics'
import { FilterChip } from '../../components/nav-bar/FilterChip'
import { LIST_LEADING_INSET, LIST_ROW_PADDING } from '../../components/list/ListGroup'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import type { Translate } from '../../i18n/mobile-i18n'
import { feedback, pressedStyle, radii, spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import type { NeedsYouAnswer } from './needs-you-held-answers'

/** What a row's answers take: its title, for each chip's spoken label, and how an answer is held. */
export type RowAnswers = { title: string; disabled: boolean; answer: NeedsYouAnswer }

export type Choice = { key?: string; label: string; quiet?: boolean; onPress: () => void }

export type InlineApprovalConsent = {
  toolName?: string
  description?: string
  decisionReason?: string
  blockedPath?: string
  detail?: string
}

export const sent = (t: Translate, label: string): string =>
  t('bots.needs.sent', 'Sent “{{answer}}”', { answer: label })

export const somethingWrong = (t: Translate): string =>
  t('common.loadError.generic', 'Something went wrong. Try again.')

/** Request-bound approval context drawn directly above inline approval chips, matching the full card. */
export function NeedsYouApprovalContext({ consent }: { consent: InlineApprovalConsent }) {
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const t = useMobileTranslation()
  const [expanded, setExpanded] = useState(false)
  const shell = consent.detail
    ? readShellApprovalDetail(consent.detail, consent.toolName, consent.description)
    : null
  const text = shell?.command ?? consent.detail
  const preview = text ? approvalDetailPreview(text) : undefined
  // Allow grants the sandbox opt-out too, so it never waits behind Details.
  const unsandboxed =
    shell?.otherArguments?.startsWith('{"dangerouslyDisableSandbox":true') === true
  const otherArguments = expanded || unsandboxed ? shell?.otherArguments : null
  // While otherArguments is collapsed, do not treat it as already displaying blockedPath.
  const neededPath = approvalBlockedPathToShow(
    shell && !otherArguments ? { ...consent, toolName: undefined, detail: preview } : consent
  )
  const hasMore = preview !== text || (Boolean(shell?.otherArguments) && !unsandboxed)
  if (!consent.description && !consent.decisionReason && !neededPath && !text && !otherArguments) {
    return null
  }
  return (
    <View testID="needs-you-approval-context" style={styles.context}>
      {consent.description ? <Text style={styles.line}>{consent.description}</Text> : null}
      {consent.decisionReason ? (
        <Text style={styles.line}>
          <Text style={styles.lineLabel}>{t('chat.permission.reason', 'Reason: ')}</Text>
          {consent.decisionReason}
        </Text>
      ) : null}
      {neededPath ? (
        <Text style={styles.line}>
          <Text style={styles.lineLabel}>
            {t('chat.permission.needsAccessTo', 'Needs access to: ')}
          </Text>
          {neededPath}
        </Text>
      ) : null}
      {text ? (
        <View style={styles.codeBox}>
          <Text selectable style={styles.code}>
            {expanded ? text : preview}
          </Text>
        </View>
      ) : null}
      {otherArguments ? (
        <Text selectable style={styles.otherArguments}>
          {otherArguments}
        </Text>
      ) : null}
      {hasMore ? (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ expanded }}
          onPress={() => setExpanded((open) => !open)}
          hitSlop={8}
          style={({ pressed }) => [styles.detailsRow, pressed && pressedStyle]}
        >
          <Text style={styles.detailsText}>
            {expanded ? t('common.hideDetails', 'Hide details') : t('common.details', 'Details')}
          </Text>
          <ChevronDown
            size={14}
            color={colors.textSecondary}
            style={expanded ? styles.chevronOpen : undefined}
          />
        </Pressable>
      ) : null}
    </View>
  )
}

/** A binary approval has explicit decline and allow buttons. Other choices stay in a wrapping row. */
export function NeedsYouChips({
  choices,
  onOpen,
  title,
  disabled,
  approval = false
}: Omit<RowAnswers, 'answer'> & {
  choices: readonly Choice[]
  onOpen?: () => void
  approval?: boolean
}) {
  const styles = useThemedStyles(stylesSheet)
  const t = useMobileTranslation()
  if (approval && choices.length === 2 && !!choices[0].quiet !== !!choices[1].quiet) {
    const ordered = choices[0].quiet ? choices : [choices[1], choices[0]]
    return (
      <View style={styles.decisions}>
        {ordered.map((choice) => (
          <MotionPressable
            key={choice.key}
            accessibilityRole="button"
            accessibilityLabel={t('bots.needs.actionFor', '{{action}}: {{title}}', {
              action: choice.label,
              title
            })}
            disabled={disabled}
            onPress={() => {
              triggerSelection()
              choice.onPress()
            }}
            style={[styles.decision, choice.quiet && styles.decline, disabled && styles.disabled]}
          >
            <Text style={[styles.decisionText, choice.quiet && styles.declineText]}>
              {choice.label}
            </Text>
          </MotionPressable>
        ))}
      </View>
    )
  }
  const tagged = choices.map((choice, index) => ({
    ...choice,
    chipKey: `choice:${choice.key ?? index}:${choice.label}`
  }))
  const all = [...tagged.filter((c) => !c.quiet), ...tagged.filter((c) => c.quiet)]
  if (onOpen) {
    const label =
      choices.length > 0 ? t('chat.ask.other', 'Other…') : t('bots.needs.answer', 'Answer…')
    all.push({ chipKey: 'open', label, quiet: true, onPress: onOpen })
  }
  return (
    <View style={styles.chips}>
      {all.map((choice) => (
        <FilterChip
          key={choice.chipKey}
          label={choice.label}
          variant={choice.quiet ? 'quiet' : 'answer'}
          disabled={disabled}
          accessibilityLabel={t('bots.needs.actionFor', '{{action}}: {{title}}', {
            action: choice.label,
            title
          })}
          onPress={choice.onPress}
        />
      ))}
    </View>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  context: {
    gap: spacing.xsm,
    paddingHorizontal: LIST_ROW_PADDING,
    paddingBottom: spacing.sm
  },
  line: { ...type.rowSubtitle, color: colors.textSecondary },
  lineLabel: { color: colors.textPrimary, fontWeight: '600' },
  codeBox: {
    paddingVertical: spacing.xs,
    paddingHorizontal: spacing.sm,
    borderRadius: radii.control,
    backgroundColor: colors.bgRaised
  },
  code: { ...type.codeDense, color: colors.textPrimary },
  otherArguments: { ...type.codeDense, color: colors.textMuted },
  detailsRow: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.xxs,
    alignSelf: 'flex-start'
  },
  detailsText: { ...type.buttonCompact, color: colors.textSecondary },
  chevronOpen: { transform: [{ rotate: '180deg' }] },
  decisions: {
    flexDirection: 'row',
    gap: spacing.sm,
    paddingHorizontal: LIST_ROW_PADDING,
    paddingTop: spacing.xs,
    paddingBottom: spacing.md
  },
  decision: {
    flex: 1,
    minHeight: 44,
    alignItems: 'center',
    justifyContent: 'center',
    padding: spacing.sm,
    borderRadius: radii.pill,
    backgroundColor: colors.createActionFill
  },
  decline: { backgroundColor: colors.translucentFill },
  disabled: { opacity: feedback.disabledOpacity },
  decisionText: { ...type.buttonCompact, color: colors.onCreateActionFill, textAlign: 'center' },
  declineText: { color: colors.statusAmberText },
  // Each pill's 44 pt touch box already spaces it from the row's last line.
  chips: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    columnGap: spacing.sm,
    marginTop: -spacing.sm,
    paddingLeft: LIST_LEADING_INSET,
    paddingRight: LIST_ROW_PADDING,
    paddingBottom: spacing.xs
  }
}))
