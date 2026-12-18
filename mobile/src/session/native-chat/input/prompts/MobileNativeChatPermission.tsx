import { memo, useRef, useState, type ReactNode } from 'react'
import {
  ActivityIndicator,
  ScrollView,
  Text,
  View,
  type HostInstance,
  type LayoutChangeEvent
} from 'react-native'
import { Ellipsis, ShieldCheck } from 'lucide-react-native'
import { isCommandToolName } from '../../../../../../src/shared/native-chat/tools/native-chat-tool-activity'
import { MotionPressable } from '../../../../components/MotionPressable'
import { MobilePendingButton } from '../../../../components/controls/MobilePendingButton'
import { useMobilePendingControl } from '../../../../components/controls/use-mobile-pending-control'
import { PullDownMenu } from '../../../../components/nav-bar/PullDownMenu'
import type { ActionSheetAction } from '../../../../components/sheets/ActionSheetModal'
import { feedback } from '../../../../theme/mobile-theme'
import { useThemedStyles } from '../../../../theme/themed-styles'
import {
  MORE_ICON_SIZE,
  permissionStylesSheet as stylesSheet
} from './MobileNativeChatPermission.styles'
import { useMobileColors } from '../../../../theme/use-mobile-color-scheme'
import { useMobileTranslation } from '../../../../i18n/use-mobile-translation'
import {
  isNewerApprovalSubject,
  isPlanApprovalSubject,
  isUrlApprovalSubject,
  URL_APPROVAL_DECLINE_OPTION_ID,
  URL_APPROVAL_OPEN_OPTION_ID
} from '../../../../../../src/shared/agent-session/requests/prompts/agent-session-approval-subject'
import {
  isApprovalStopOption,
  splitTwoButtonApproval,
  type MobileChatPermission,
  type PermissionOption
} from './mobile-native-chat-permission'
import { canOpenUrlRequestPage, openUrlRequestPage } from './MobileNativeChatUrlRequest'
import { structuredApprovalOptionId } from './mobile-structured-agent-prompts'
import { mobileNativeChatAskStylesSheet } from './MobileNativeChatAsk.styles'
import { MobileNativeChatPermissionContext } from './MobileNativeChatPermissionContext'
import { useMobileNativeChatPermissionDeclineWords } from './MobileNativeChatPermissionDeclineWords'
import {
  MobileNativeChatPromptCardNotNow,
  MobileNativeChatPromptCardTitle
} from './MobileNativeChatPromptCardTitle'

// Option sends are keyed by their payload; the cancel action by a key no payload can take.
const CANCEL = '\0cancel'

/** Every approval on the phone: single-edge alignment, command before reason, and Deny/Allow side by side. */
function MobileNativeChatPermissionImpl({
  permission,
  onRespond,
  onCancel,
  onCollapse,
  hideCollapseFooter = false,
  preserveTitle = false,
  onAnswerInTerminal,
  note,
  onOpenWorker,
  notice
}: {
  permission: MobileChatPermission
  onRespond: (send: string, words?: string) => Promise<boolean>
  onAnswerInTerminal?: () => void
  onCancel?: (prompt?: NonNullable<MobileChatPermission['prompt']>) => Promise<boolean>
  onCollapse?: () => void
  hideCollapseFooter?: boolean
  preserveTitle?: boolean
  note?: ReactNode
  onOpenWorker?: () => void
  notice?: string | null
}): React.JSX.Element {
  const askStyles = useThemedStyles(mobileNativeChatAskStylesSheet)
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const t = useMobileTranslation()
  // An accepted answer keeps the card locked until the host retires it (the card remounts).
  const { pending, run } = useMobilePendingControl<string>({ holdAccepted: true })
  const submitting = pending !== null
  const answersFloor = useAnswersHalfCardFloor()
  const [menuOpen, setMenuOpen] = useState(false)
  const moreAnchorRef = useRef<HostInstance | null>(null)
  const newerSubject = isNewerApprovalSubject(permission.subject)
  const url = isUrlApprovalSubject(permission.subject) ? permission.subject.url : null
  const isShell =
    !preserveTitle &&
    url === null &&
    !isPlanApprovalSubject(permission.subject) &&
    !newerSubject &&
    ((permission.toolName !== undefined && isCommandToolName(permission.toolName)) ||
      permission.title === 'Run a command?')
  const title =
    url !== null
      ? t('chat.urlRequest.title', 'Sign-in requested')
      : isShell
        ? t('chat.permission.runCommandTitle', 'Run this command?')
        : permission.title
  const respond = (option: PermissionOption, opensUrl: boolean) =>
    void run(option.send, () => {
      if (opensUrl) {
        openUrlRequestPage(url!)
      }
      return onRespond(option.send)
    })
  const cancel = onCancel && (() => void run(CANCEL, () => onCancel(permission.prompt)))
  const decline = useMobileNativeChatPermissionDeclineWords(permission, pending, run, onRespond)
  const footerFold = hideCollapseFooter ? undefined : onCollapse
  const twoButton = splitTwoButtonApproval(permission)
  // Worker requests have no session-wide option. Keep their two explicit decisions on one row.
  const direct =
    permission.options.length === 2 &&
    !permission.subject &&
    !permission.startupDialog &&
    !permission.neutralOptions
  const allow =
    direct &&
    permission.options.find(
      (option) =>
        !option.declines &&
        (option.intent === 'allow_once' || (!option.intent && option.send === 'allow'))
    )
  const deny =
    direct &&
    permission.options.find(
      (option) =>
        option.declines &&
        (option.intent === 'reject_once' || (!option.intent && option.send === 'deny'))
    )
  const pair = twoButton ?? (allow && deny ? { allow, deny } : null)
  const stackedStop = pair ? undefined : permission.options.find(isApprovalStopOption)
  const stackedOptions = stackedStop
    ? permission.options.filter((option) => option !== stackedStop)
    : permission.options
  const stopOption = twoButton?.stopOption ?? stackedStop
  const menuActions: ActionSheetAction[] = []
  if (twoButton) {
    menuActions.push({
      id: 'allowForSession',
      label:
        twoButton.session.label === 'Allow for this session'
          ? t('chat.permission.allowForSession', 'Allow for session')
          : twoButton.session.label,
      disabled: submitting || newerSubject,
      onPress: () => respond(twoButton.session, false)
    })
  }
  if (stopOption) {
    menuActions.push({
      id: 'denyAndStop',
      label: t('chat.permission.denyAndStop', 'Deny and stop'),
      destructive: true,
      disabled: submitting || newerSubject,
      onPress: () => respond(stopOption, false)
    })
  } else if (cancel && !footerFold) {
    if (!permission.cancelDismissesOnly) {
      menuActions.push({
        id: 'denyAndStop',
        label: t('chat.permission.denyAndStop', 'Deny and stop'),
        destructive: true,
        disabled: submitting,
        onPress: cancel
      })
    } else if (!twoButton || newerSubject) {
      // Non-two-button dismiss-only cards (e.g. Claude plans) and newer-host cards whose
      // buttons are disabled need a distinct dismissal path without claiming to stop the turn.
      menuActions.push({
        id: 'dismiss',
        label: t('chat.sendError.dismiss', 'Dismiss'),
        disabled: submitting,
        onPress: cancel
      })
    }
  }
  const hasMenu = !decline.typed && menuActions.length > 0
  const menuVisible = menuOpen && hasMenu && !submitting
  const menuPending =
    pending === CANCEL ||
    (twoButton !== null && pending === twoButton.session.send) ||
    (stopOption !== undefined && pending === stopOption.send)
  const showFold = !decline.typed && Boolean(onCollapse)
  const showFooterAction = !decline.typed && Boolean(footerFold)
  const showFooter = showFooterAction || Boolean(notice)
  const moreButton = hasMenu ? (
    <View ref={moreAnchorRef} collapsable={false}>
      <MotionPressable
        testID="approval-card-more"
        accessibilityRole="button"
        accessibilityLabel={t('chat.message.moreActions', 'More actions')}
        accessibilityState={{ expanded: menuVisible, disabled: submitting }}
        aria-expanded={menuVisible}
        aria-haspopup="menu"
        disabled={submitting}
        onPress={() => setMenuOpen((open) => !open)}
        style={[
          styles.moreButton,
          !showFold && styles.moreButtonFlushEnd,
          submitting && { opacity: feedback.disabledOpacity }
        ]}
      >
        {menuPending ? (
          <ActivityIndicator size="small" color={colors.textMuted} />
        ) : (
          <Ellipsis size={MORE_ICON_SIZE} color={colors.textMuted} strokeWidth={2} />
        )}
      </MotionPressable>
    </View>
  ) : null

  const renderChoice = (
    option: PermissionOption,
    { primary, opensUrl, split }: { primary: boolean; opensUrl: boolean; split?: boolean }
  ) => {
    let label = option.label
    if (opensUrl) {
      label = t('chat.urlRequest.open', 'Open sign-in page')
    } else if (
      url !== null &&
      structuredApprovalOptionId(option.send) === URL_APPROVAL_DECLINE_OPTION_ID
    ) {
      label = t('chat.urlRequest.decline', 'Decline')
    } else if (
      split &&
      primary &&
      (label === t('chat.approval.allow', 'Allow') ||
        label === t('chat.workerApproval.allow', 'Allow'))
    ) {
      label = t('chat.permission.allowOnce', 'Allow once')
    }
    return (
      <MobilePendingButton
        key={`${option.send}:${option.label}`}
        label={label}
        style={[
          askStyles.row,
          styles.option,
          split && styles.twoButton,
          primary && styles.optionPrimary
        ]}
        contentStyle={askStyles.rowBody}
        spinnerColor={
          primary ? colors.bgBase : option.declines ? colors.statusAmberText : colors.textPrimary
        }
        pending={pending === option.send}
        disabled={submitting || newerSubject || (opensUrl && !canOpenUrlRequestPage(url!))}
        onPress={() => respond(option, opensUrl)}
      >
        <Text
          style={[
            askStyles.rowTitle,
            styles.optionTitle,
            primary && styles.optionTitlePrimary,
            option.declines && styles.optionTitleDestructive
          ]}
        >
          {label}
        </Text>
      </MobilePendingButton>
    )
  }

  return (
    <View
      testID="native-chat-approval-card"
      style={[askStyles.card, styles.card]}
      onLayout={pair ? undefined : answersFloor.onCardLayout}
    >
      <ScrollView
        style={styles.scroll}
        contentContainerStyle={styles.scrollContent}
        nestedScrollEnabled
      >
        <MobileNativeChatPromptCardTitle
          flush
          icon={<ShieldCheck size={17} color={colors.statusAmberText} strokeWidth={1.8} />}
          trailing={moreButton}
          onFold={decline.typed ? undefined : onCollapse}
          foldDisabled={submitting}
        >
          <Text style={styles.status}>{t('chat.permission.pending', 'Awaiting approval')}</Text>
        </MobileNativeChatPromptCardTitle>
        <Text style={styles.request}>{title}</Text>
        <MobileNativeChatPermissionContext
          permission={permission}
          newerSubject={newerSubject}
          onOpenWorker={onOpenWorker}
          note={note}
        />
      </ScrollView>
      {pair ? (
        <View testID="native-chat-approval-actions" style={styles.answers}>
          {decline.hint}
          {!decline.typed ? (
            <View style={styles.twoButtonRow}>
              {renderChoice(pair.deny, { primary: false, opensUrl: false, split: true })}
              {renderChoice(pair.allow, { primary: true, opensUrl: false, split: true })}
            </View>
          ) : null}
        </View>
      ) : (
        <ScrollView
          testID="native-chat-approval-actions"
          style={[styles.answersScroll, answersFloor.answersStyle]}
          contentContainerStyle={styles.answers}
          onContentSizeChange={answersFloor.onAnswersSize}
          nestedScrollEnabled
        >
          {decline.hint}
          {!decline.typed &&
          (stackedOptions.length > 0 || (permission.options.length === 0 && onAnswerInTerminal)) ? (
            <View style={styles.options}>
              {stackedOptions.map((option, index) =>
                renderChoice(option, {
                  opensUrl:
                    url !== null &&
                    structuredApprovalOptionId(option.send) === URL_APPROVAL_OPEN_OPTION_ID,
                  primary: index === 0 && !permission.neutralOptions && !option.declines
                })
              )}
              {permission.options.length === 0 && onAnswerInTerminal ? (
                <MotionPressable
                  key="terminal"
                  accessibilityRole="button"
                  style={[askStyles.row, styles.option]}
                  onPress={onAnswerInTerminal}
                >
                  <Text style={[askStyles.rowTitle, styles.optionTitle]}>
                    {t('chat.promptCard.answerInTerminal', 'Answer in terminal')}
                  </Text>
                </MotionPressable>
              ) : null}
            </View>
          ) : null}
        </ScrollView>
      )}
      {showFooter ? (
        <View
          style={[askStyles.footer, styles.footer, decline.line ? styles.footerAboveReply : null]}
        >
          {showFooterAction ? (
            <MobileNativeChatPromptCardNotNow
              onFold={footerFold}
              cancelStops={false}
              pending={false}
              disabled={submitting}
            />
          ) : null}
          {notice ? (
            <Text style={askStyles.notice} accessibilityRole="alert">
              {notice}
            </Text>
          ) : null}
        </View>
      ) : decline.line ? null : (
        <View style={styles.bottomPad} />
      )}
      {decline.line}
      {hasMenu ? (
        <PullDownMenu
          visible={menuVisible}
          anchorRef={moreAnchorRef}
          align="end"
          groups={[menuActions]}
          onClose={() => setMenuOpen(false)}
        />
      ) : null}
    </View>
  )
}

export const MobileNativeChatPermission = memo(MobileNativeChatPermissionImpl)

function useAnswersHalfCardFloor() {
  const [cardHeight, setCardHeight] = useState(0)
  const [answersHeight, setAnswersHeight] = useState(0)
  return {
    answersStyle: { minHeight: Math.min(answersHeight, cardHeight / 2) },
    onCardLayout: (event: LayoutChangeEvent) => setCardHeight(event.nativeEvent.layout.height),
    onAnswersSize: (_width: number, height: number) => setAnswersHeight(height)
  }
}
