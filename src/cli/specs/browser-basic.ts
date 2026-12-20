import type { CommandSpec } from '../discovery/command-spec'
import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'
import { withBrowserPageTarget } from './browser-page-target'
import { BROWSER_WAIT_DEFAULT_TIMEOUT_MS } from '../../shared/browser/automation/browser-wait-timeout'

export const BROWSER_BASIC_COMMAND_SPECS: CommandSpec[] = withBrowserPageTarget([
  {
    path: ['browser', 'identity', 'get'],
    summary: 'Show the browser identity configured on this Karas host',
    usage: 'karas browser identity get [--json]',
    aliases: [['browser', 'identity', 'show']],
    allowedFlags: [...GLOBAL_FLAGS]
  },
  {
    path: ['browser', 'identity', 'set'],
    summary: 'Choose the browser identity for pages this Karas host renders',
    usage: 'karas browser identity set --mode <clean|native> [--reset] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'mode', 'reset'],
    booleanFlags: ['reset'],
    notes: ["Pages a paired desktop renders for this host use that desktop's identity."]
  },
  {
    path: ['open-url'],
    summary: 'Open a URL on the paired client that hosts this terminal',
    usage: 'karas open-url --url <url> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'url', 'worktree'],
    notes: ['`karas <http(s) url>` is shorthand, so headless terminals can use karas as BROWSER.']
  },
  {
    path: ['snapshot'],
    summary: 'Capture an accessibility snapshot of the active browser tab',
    usage:
      'karas snapshot [--interactive] [--compact] [--depth <n>] [--selector <css>] [--urls] [--delta | --full] [--worktree <selector>] [--json]',
    allowedFlags: [
      ...GLOBAL_FLAGS,
      'interactive',
      'compact',
      'depth',
      'selector',
      'urls',
      'delta',
      'full',
      'worktree'
    ],
    notes: [
      'Without flags the snapshot is the whole accessibility tree, including page text.',
      'Each page keeps one --delta baseline: a navigation, a large change or different flags return the whole tree again and replace it.'
    ]
  },
  {
    path: ['screenshot'],
    summary: 'Save a viewport screenshot of the active browser tab and print its path',
    usage:
      'karas screenshot [--format <png|jpeg>] [--if-changed] [--annotate] [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'format', 'if-changed', 'annotate', 'worktree'],
    notes: [
      "In Karas's desktop browser the image is in CSS pixels, so its x/y match page coordinates for `karas mouse`."
    ]
  },
  {
    path: ['click'],
    summary: 'Click a browser element by ref or CSS/XPath selector',
    usage:
      'karas click (--element <ref|selector> | --selector <css|xpath>) [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'worktree'],
    notes: [
      'Dispatches a trusted browser click, including when targeting an element with --selector.'
    ]
  },
  {
    path: ['fill'],
    summary: 'Clear and fill a browser input by ref or CSS/XPath selector',
    usage:
      'karas fill (--element <ref|selector> | --selector <css|xpath>) (--value <text> | --value-stdin) [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'value', 'value-stdin', 'worktree'],
    notes: ['--value-stdin drops one trailing newline and rejects empty input.']
  },
  {
    path: ['type'],
    summary: 'Type text at the current browser focus',
    usage: 'karas type --input <text> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'input', 'worktree']
  },
  {
    path: ['select'],
    summary: 'Select a dropdown option by ref or CSS/XPath selector',
    usage:
      'karas select (--element <ref|selector> | --selector <css|xpath>) --value <value> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'value', 'worktree']
  },
  {
    path: ['scroll'],
    summary: 'Scroll the browser viewport',
    usage:
      'karas scroll --direction <up|down> [--amount <pixels>] [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'direction', 'amount', 'worktree']
  },
  {
    path: ['goto'],
    summary: 'Navigate the active browser tab to a URL',
    usage: 'karas goto --url <url> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'url', 'worktree']
  },
  {
    path: ['back'],
    summary: 'Navigate back in browser history',
    usage: 'karas back [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'worktree']
  },
  {
    path: ['reload'],
    summary: 'Reload the active browser tab',
    usage: 'karas reload [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'worktree']
  },
  {
    path: ['eval'],
    summary: 'Evaluate JavaScript in the browser page context',
    usage: 'karas eval --expression <js> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'expression', 'worktree']
  },
  {
    path: ['wait'],
    summary: 'Wait for element, text, URL, load state, JS condition, or timeout',
    usage:
      'karas wait [--selector <sel>] [--timeout <ms>] [--text <text>] [--url <pattern>] [--load <state>] [--fn <js>] [--state <hidden|visible>] [--worktree <selector>] [--json]',
    allowedFlags: [
      ...GLOBAL_FLAGS,
      'selector',
      'timeout',
      'text',
      'url',
      'load',
      'fn',
      'state',
      'worktree'
    ],
    notes: [
      `With a condition, --timeout is how long to wait for it (default ${BROWSER_WAIT_DEFAULT_TIMEOUT_MS} ms). Without one, --timeout is a plain pause.`
    ]
  },
  {
    path: ['check'],
    summary: 'Check a checkbox/radio by ref or CSS/XPath selector',
    usage:
      'karas check (--element <ref|selector> | --selector <css|xpath>) [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'worktree']
  },
  {
    path: ['uncheck'],
    summary: 'Uncheck a checkbox/radio by ref or CSS/XPath selector',
    usage:
      'karas uncheck (--element <ref|selector> | --selector <css|xpath>) [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'worktree']
  },
  {
    path: ['focus'],
    summary: 'Focus a browser element by ref or CSS/XPath selector',
    usage:
      'karas focus (--element <ref|selector> | --selector <css|xpath>) [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'worktree']
  },
  {
    path: ['clear'],
    summary: 'Clear an input element by ref or CSS/XPath selector',
    usage:
      'karas clear (--element <ref|selector> | --selector <css|xpath>) [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'worktree']
  },
  {
    path: ['select-all'],
    summary: 'Select all text in an input by ref or CSS/XPath selector',
    usage:
      'karas select-all (--element <ref|selector> | --selector <css|xpath>) [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'worktree']
  },
  {
    path: ['keypress'],
    summary: 'Press a key (Enter, Tab, Escape, ArrowDown, etc.)',
    usage: 'karas keypress --key <name> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'key', 'worktree']
  },
  {
    path: ['pdf'],
    summary: 'Save the active browser tab as a PDF and print its path',
    usage: 'karas pdf [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'worktree']
  },
  {
    path: ['full-screenshot'],
    summary: 'Save a full-page screenshot (beyond viewport) and print its path',
    usage: 'karas full-screenshot [--format <png|jpeg>] [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'format', 'worktree']
  },
  {
    path: ['hover'],
    summary: 'Hover over a browser element by ref or CSS/XPath selector',
    usage:
      'karas hover (--element <ref|selector> | --selector <css|xpath>) [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'worktree']
  },
  {
    path: ['drag'],
    summary: 'Drag from one element to another',
    usage: 'karas drag --from <ref|selector> --to <ref|selector> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'from', 'to', 'worktree']
  },
  {
    path: ['upload'],
    summary: 'Upload files to a file input, or to the one a picker button opens',
    usage:
      'karas upload (--element <ref|selector> | --selector <css|xpath>) --files <path,...> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'element', 'selector', 'files', 'worktree']
  },
  {
    path: ['tab', 'list'],
    summary: 'List open browser tabs',
    usage: 'karas tab list [--worktree <selector|all>] [--show-profile] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'worktree', 'show-profile'],
    notes: [
      'Without --worktree, lists the current worktree, or every worktree when none resolves. Pass --worktree all to list every worktree.'
    ]
  },
  {
    path: ['tab', 'show'],
    summary: 'Show one browser tab by page id',
    usage: 'karas tab show --page <id> [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'page', 'worktree']
  },
  {
    path: ['tab', 'annotations'],
    summary: "Show the notes the user left on a browser tab and hasn't sent yet",
    usage: 'karas tab annotations [--page <id>] [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'page', 'worktree']
  },
  {
    path: ['tab', 'current'],
    summary: 'Show the current browser tab',
    usage: 'karas tab current [--worktree <selector|all>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'worktree']
  },
  {
    path: ['tab', 'switch'],
    summary: 'Switch the active browser tab',
    usage:
      'karas tab switch (--index <n> | --page <id>) [--worktree <selector>] [--focus] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'index', 'page', 'worktree', 'focus']
  },
  {
    path: ['tab', 'create'],
    summary: 'Create a new browser tab in the current worktree',
    usage:
      'karas tab create [--url <url>] [--worktree <selector>] [--profile <id>] [--split <right|left|down|up>] [--headless] [--focus] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'url', 'worktree', 'profile', 'split', 'headless', 'focus'],
    booleanFlags: ['headless'],
    notes: [
      "The tab opens behind the visible one; --focus shows it in its worktree without switching worktrees. On a Linux server, WSL or SSH host, the tab opens on the Karas desktop that shows that host's tabs, and the command fails when none can. --headless opens it in the host's own headless browser instead, which no desktop or phone shows."
    ]
  },
  {
    path: ['tab', 'close'],
    destructive: true,
    summary: 'Close a browser tab',
    usage: 'karas tab close [--index <n>] [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'index', 'worktree']
  },
  {
    path: ['exec'],
    summary: 'Run any agent-browser command against the active browser tab',
    usage: 'karas exec --command "<agent-browser command>" [--worktree <selector>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'command', 'worktree']
  }
])
