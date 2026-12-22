import type english from '@/i18n/locales/en.json'
import { useTranslate, type Translate } from '@/i18n/use-translate'

export type TriggerCopy = typeof english.triggerPanel

// The translation scope replaces t whenever the locale or loaded resources change.
const translations = new WeakMap<Translate, TriggerCopy>()

export function useTriggerCopy(): TriggerCopy {
  const t = useTranslate()
  const cached = translations.get(t)
  if (cached) {
    return cached
  }
  const copy = {
    title: t('triggerPanel.title', 'Triggers'),
    add: t('triggerPanel.add', 'New trigger'),
    pick: t('triggerPanel.pick', 'Add trigger'),
    builtin: t('triggerPanel.builtin', 'Built-in engine'),
    plugins: t('triggerPanel.plugins', 'Installed plugins'),
    manage: t('triggerPanel.manage', 'Manage or install more trigger plugins'),
    scheduleHint: t('triggerPanel.scheduleHint', 'Run on a schedule or at a fixed interval'),
    loopHint: t('triggerPanel.loopHint', 'Repeat until a condition or limit is reached'),
    githubHint: t('triggerPanel.githubHint', 'Follow issues, pull requests and checks'),
    unavailable: t('triggerPanel.unavailable', 'Plugin unavailable'),
    legacy: t('triggerPanel.legacy', 'Legacy automations'),
    runs: t('triggerPanel.runs', 'Run history'),
    inspector: t('triggerPanel.inspector', 'Toggle inspector'),
    instance: t('triggerPanel.instance', 'Instance name'),
    remove: t('triggerPanel.remove', 'Delete instance'),
    removeHint: t(
      'triggerPanel.removeHint',
      'Delete “{name}”? This stops the trigger and removes its configuration.'
    ),
    cancel: t('triggerPanel.cancel', 'Cancel'),
    discard: t('triggerPanel.discard', 'Discard'),
    save: t('triggerPanel.save', 'Save'),
    noSources: t('triggerPanel.noSources', 'No matching triggers'),
    noBot: t('triggerPanel.noBot', 'No Bot'),
    enableFirst: t('triggerPanel.enableFirst', 'Enable the trigger first'),
    saveFirst: t('triggerPanel.saveFirst', 'Save your configuration first'),
    shadowMode: t('triggerPanel.shadowMode', 'Read-only shadow mode'),
    shadowNote: t('triggerPanel.shadowNote', 'Events are recorded without creating Bot tasks.'),
    shadowStatus: t('triggerPanel.shadowStatus', 'Shadow · Not sent'),
    scope: t('triggerPanel.scope', 'Run scope'),
    scopeAll: t('triggerPanel.scopeAll', 'All triggers'),
    scopeSelected: t('triggerPanel.scopeSelected', 'Selected only'),
    unknownSource: t('triggerPanel.unknownSource', 'Removed trigger'),
    invalidField: t('triggerPanel.invalidField', 'Check the value for {label}.'),
    requiredField: t('triggerPanel.requiredField', 'Enter a value for {label}.'),
    invalidRepo: t('triggerPanel.invalidRepo', 'Enter a repository as owner/repo.'),
    secretHint: t(
      'triggerPanel.secretHint',
      'Enter a credential reference. Keep the secret in your credential store.'
    ),
    choose: t('triggerPanel.choose', 'Select…'),
    none: t('triggerPanel.none', 'None'),
    unitSecond: t('triggerPanel.unitSecond', 'sec'),
    unitMinute: t('triggerPanel.unitMinute', 'min'),
    unitHour: t('triggerPanel.unitHour', 'hr'),
    invalidName: t('triggerPanel.invalidName', 'Enter a name.'),
    invalidPrompt: t('triggerPanel.invalidPrompt', 'Enter a prompt.'),
    all: t('triggerPanel.all', 'All'),
    schedule: t('triggerPanel.schedule', 'Schedule'),
    loop: t('triggerPanel.loop', 'Loop'),
    stream: t('triggerPanel.stream', 'Streams'),
    events: t('triggerPanel.events', 'Events'),
    issue: t('triggerPanel.issue', 'Issues'),
    pull_request: t('triggerPanel.pull_request', 'Pull requests'),
    check: t('triggerPanel.check', 'Checks'),
    review: t('triggerPanel.review', 'Daily review'),
    watch: t('triggerPanel.watch', 'Status watch'),
    githubName: t('triggerPanel.githubName', 'GitHub activity'),
    feishuName: t('triggerPanel.feishuName', 'Feishu'),
    synthetic: t('triggerPanel.synthetic', 'Synthetic events only · No messages sent'),
    repoEmpty: t(
      'triggerPanel.repoEmpty',
      'Choose a repository to follow issues, pull requests and checks'
    ),
    running: t('triggerPanel.running', 'Enabled'),
    paused: t('triggerPanel.paused', 'Paused'),
    isolated: t('triggerPanel.isolated', 'Shadow'),
    unbound: t('triggerPanel.unbound', 'Unbound'),
    lastRun: t('triggerPanel.lastRun', 'Last run'),
    noRun: t('triggerPanel.noRun', 'No runs yet'),
    historyTitle: t('triggerPanel.historyTitle', 'Recent runs'),
    emptyHint: t(
      'triggerPanel.emptyHint',
      'Run a preview to check your setup without creating an item.'
    ),
    previewAction: t('triggerPanel.previewAction', 'Dry run'),
    simulateAction: t('triggerPanel.simulateAction', 'Simulate'),
    creates: t('triggerPanel.creates', 'Creates a task for the selected bot'),
    savedNotice: t('triggerPanel.savedNotice', 'Saved'),
    pendingChanges: t('triggerPanel.pendingChanges', 'Unsaved changes'),
    historyKey: t('triggerPanel.historyKey', 'Conversation key'),
    historyItem: t('triggerPanel.historyItem', 'Item ID'),
    historyDetail: t('triggerPanel.historyDetail', 'Details'),
    historyCursor: t('triggerPanel.historyCursor', 'Current cursor'),
    previewStatus: t('triggerPanel.previewStatus', 'Dry run'),
    simulated: t('triggerPanel.simulated', 'Simulated event'),
    delivered: t('triggerPanel.delivered', 'Delivered'),
    blocked: t('triggerPanel.blocked', 'Blocked'),
    failed: t('triggerPanel.failed', 'Failed'),
    cancelled: t('triggerPanel.cancelled', 'Cancelled'),
    pending: t('triggerPanel.pending', 'Queued'),
    sending: t('triggerPanel.sending', 'Delivering'),
    received: t('triggerPanel.received', 'Received'),
    evaluated: t('triggerPanel.evaluated', 'Evaluated'),
    eventsCount: t('triggerPanel.eventsCount', '{count} events'),
    singleEvent: t('triggerPanel.singleEvent', '1 event'),
    activeCount: t('triggerPanel.activeCount', '{active}/{total} enabled'),
    summaryDaily: t('triggerPanel.summaryDaily', 'Daily at {time}'),
    summaryInterval: t('triggerPanel.summaryInterval', 'Every {time}'),
    roundLimit: t('triggerPanel.roundLimit', 'Up to {count} rounds'),
    needsAttention: t('triggerPanel.needsAttention', 'Needs attention'),
    conditionMet: t('triggerPanel.conditionMet', 'Condition met'),
    expired: t('triggerPanel.expired', 'Budget reached'),
    limit: t('triggerPanel.limit', 'Round limit reached'),
    missed: t('triggerPanel.missed', 'Outside grace period'),
    resultCount: t('triggerPanel.resultCount', '{accepted} accepted · {duplicate} duplicate'),
    feed: t('triggerPanel.feed', 'Incoming events'),
    configBot: t('triggerPanel.configBot', 'Bot'),
    configChooseBot: t('triggerPanel.configChooseBot', 'Choose a Bot'),
    configNoBots: t('triggerPanel.configNoBots', 'No Bots available'),
    configUnavailable: t('triggerPanel.configUnavailable', 'Unavailable'),
    configSchedule: t('triggerPanel.configSchedule', 'Schedule'),
    configCron: t('triggerPanel.configCron', 'Cron'),
    configInterval: t('triggerPanel.configInterval', 'Interval'),
    configExpression: t('triggerPanel.configExpression', 'Cron expression'),
    configTimeZone: t('triggerPanel.configTimeZone', 'Time zone'),
    configInvalidCron: t(
      'triggerPanel.configInvalidCron',
      'Enter a valid five-field cron expression.'
    ),
    configInvalidZone: t(
      'triggerPanel.configInvalidZone',
      'Enter a time zone such as Europe/Berlin.'
    ),
    configEvery: t('triggerPanel.configEvery', 'Every'),
    configRepeat: t('triggerPanel.configRepeat', 'Repeat every'),
    configPoll: t('triggerPanel.configPoll', 'Check every'),
    configInitialInterval: t('triggerPanel.configInitialInterval', 'Initial interval'),
    configPollMinimum: t('triggerPanel.configPollMinimum', 'Check at most once a minute.'),
    configRepository: t('triggerPanel.configRepository', 'Repository'),
    configPrNumber: t('triggerPanel.configPrNumber', 'Pull request number'),
    configCondition: t(
      'triggerPanel.configCondition',
      'Add a repository and pull request number to trigger only when the pull request closes.'
    ),
    configPrompt: t('triggerPanel.configPrompt', 'Prompt'),
    configAdvanced: t('triggerPanel.configAdvanced', 'Advanced timing'),
    configGrace: t('triggerPanel.configGrace', 'Grace period'),
    configRounds: t('triggerPanel.configRounds', 'Max rounds'),
    configBudget: t('triggerPanel.configBudget', 'Time limit'),
    configBackoff: t('triggerPanel.configBackoff', 'Backoff multiplier (×)'),
    configDebounce: t('triggerPanel.configDebounce', 'Debounce'),
    configMaxWait: t('triggerPanel.configMaxWait', 'Max wait'),
    configBatchHint: t(
      'triggerPanel.configBatchHint',
      'Events are grouped until the debounce period passes without a new event or the maximum wait is reached.'
    ),
    configSeconds: t('triggerPanel.configSeconds', 'Seconds'),
    configMinutes: t('triggerPanel.configMinutes', 'Minutes'),
    configHours: t('triggerPanel.configHours', 'Hours'),
    configUnit: t('triggerPanel.configUnit', 'Unit')
  }
  translations.set(t, copy)
  return copy
}
