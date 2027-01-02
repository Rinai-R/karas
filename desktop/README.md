# Karas for macOS

The Karas desktop app, written in Rust with GPUI and `libghostty-vt`.

## Requirements

- A Mac with the Xcode Command Line Tools
- [rustup](https://rustup.rs), which installs the toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml)

Sessions run in `herdr-core` from [Herdr](https://herdr.dev), which Karas shares with Herdr and other clients. Karas starts it if it is installed but not running, and offers to install it if it is missing. It can be updated from Settings > About; sessions keep running.

The first build downloads a prebuilt `libghostty-vt` and checks its hash. To link your own copy instead, set `GHOSTTY_VT_LIB_DIR` to the directory containing `libghostty-vt.a`.

## Build

```bash
cargo run --release --bin Karas             # run Karas Dev from source
cargo test -p karas-core -p karas-gpui      # test
./package-macos.sh                          # build dist/Karas.app, a zip and a dmg (needs Python 3.11)
./package-macos.sh install                  # build Karas and put it in /Applications
./package-macos.sh dev                      # build dist/Karas Dev.app
```

Every build except the packaged Karas is Karas Dev. It keeps its settings, bots, workspaces, drafts and waiting messages in `~/.config/karas-dev`, so both can be open at once. They show the same sessions. To give Karas Dev a `herdr-core` of its own, start it with `HC_SESSION=dev` and without `HC_TERMINAL_SOCKET`, which is set in Herdr's terminals.

The app is not notarized. Built like this it is ad-hoc signed as well, and doesn't update itself: run `install` again and reopen Karas.

## Releases

Pushing a tag such as `v0.3.4`, the version in `Cargo.toml`, runs the tests and publishes Karas signed with the project's own certificate: a dmg to install it from, and a zip that updates are taken from. A Karas from there looks for new releases every few hours, puts a newer one in its own place if it is signed with the same certificate, and offers to restart. `"updates": false` turns that off. Settings > About looks at once.

## Settings

Karas reads `~/.config/karas/settings.jsonc` and applies changes when the file is saved. If the file has an error, the last working settings stay in use. Previous versions can be restored from the settings page.

```jsonc
{
  "language": "system", // system, en, zh
  "appearance": "dark", // system, light, dark
  "theme": "herdr",
  // material: none, sidebar, frosted, glass, glass-clear
  // opacity is the sidebar's, "mainOpacity" the conversation's. With the same for both, the two
  // stay as far apart as in the theme, whatever is behind the window.
  // "sidebarColor" and "mainColor" take a color such as "#16213d". It is made as dark, or in a
  // light theme as light, as the text on it needs.
  // "image" puts a picture behind the window, such as { "path": "~/Pictures/sea.jpg", "fit": "auto" }.
  // It is never stretched. fit: cover, contain, corner, tile, mirror, or auto to go by its shape.
  // "x" and "y" (0 to 1) say which part stays in view or where it lies, "zoom" 0.25 to 4, "blur"
  // 0 to 60. "lightImage" takes its place in a light window.
  "window": { "material": "none", "opacity": 0.78 },
  "ui": { "font": "System" },
  "chat": {
    "fontSize": 13, // also of what you type, 10 to 24
    "width": 780, // the most its column takes, 480 to 2400
    "expand": { "thinking": true, "read": true, "edit": true, "bash": true, "other": true }
  },
  "sidebar": { "width": 266 },
  "terminal": { "font": "JetBrains Mono", "fontSize": 14, "lineHeight": 1.25, "fontWeight": 400 }, // the font is also that of code
  "paneGap": 8, // 0, 4, 8, 12
  "voice": { "enabled": false, "language": "zh-CN", "mode": "hold" }, // hold, toggle
  "skills": { "openui": true, "diagrams": true, "workspace": true, "topic": true },
  "archive": { "enabled": true, "afterHours": 24 }, // 1 to 8760
  "updates": true,
  "relay": "https://dsh.r2049.cn", // what phones and other Macs are paired through
  // a script wakes the bot with: Karas trigger emit Deploys "v2.4.1 failed"
  "triggers": [{ "name": "Deploys", "bot": "ATRI", "prompt": "See whether something is wrong." }]
}
```

| Variable             | Purpose                                                                              |
| -------------------- | ------------------------------------------------------------------------------------ |
| `KARAS_CONFIG_HOME`  | Keep settings, bots and workspaces in another directory                              |
| `HC_SESSION`         | Use another `herdr-core` session. The default is `default`                           |
| `HC_TERMINAL_SOCKET` | Connect to this `herdr-core` socket. Karas doesn't start or update what is behind it, unless it is the session's own |

## Skills

Agents started from Karas (omp, Claude Code, Codex and pi) are told which built-in skills are on and read one when they need it. Nothing is written to their own skill folders. A change applies to sessions started afterwards. Codex isn't told if its `config.toml` sets `developer_instructions`, which Karas would replace.

- `openui`: cards, tables, charts and forms in a reply. In the terminal view they appear above the terminal.
- `diagrams`: Mermaid, SVG, formulas and pictures in a reply
- `workspace`: arrange the sidebar, and open or close parts of the window
- `topic`: group chats of several agents. Only bots and the members of a topic are told of it.

Sessions and scripts can use the app's own binary too:

```bash
dist/Karas.app/Contents/MacOS/Karas skill
dist/Karas.app/Contents/MacOS/Karas workspace help
dist/Karas.app/Contents/MacOS/Karas topic help
dist/Karas.app/Contents/MacOS/Karas memory help
dist/Karas.app/Contents/MacOS/Karas app help
```

## Bots

A bot leads: it splits what you ask for, gives the work to workers, checks what they report and answers you. It asks you before anything is merged, pushed, released or deleted, or live settings are changed. It is told so when its session starts, after the prompt you wrote for it, which goes first where the two differ.

- Whatever a bot's session starts is listed under the bot, with `Karas workspace run` as well as with `hc run`. Move it to another bot or to the chats from its menu and it stays there.
- `Karas workspace run` uses the model and effort of the session it is called from, unless `--model` and `--effort` say otherwise or it starts another agent. If that session is in a Herdr space, the new one gets a tab in the same space. Herdr doesn't show sessions that are in no space, such as those of a bot started in Karas.
- If herdr-core or the computer goes down, a worker comes back in its conversation with its instructions and goes on with what it was doing. omp does that by itself, unless the bot's prompt has an `@` in it. Other agents, and such a bot, come back once you write to them.

### Workers on other computers

`Karas workspace run <workspace> --on <computer>` starts a worker on another computer, in the folder at the same place in the home there, or the one given with `--folder`. That is one that herdr-core reaches with ssh, or a Mac that is paired in **Settings > Remote control** and allows this Mac to hand out work there. The agent has to be installed there. Its row and its header name the computer.

- It has the agent's own model and effort there, unless `--model` and `--effort` say otherwise.
- What a worker says at the end of each turn is passed on to the session that gave it the work. Karas does that, so it has to be open. What was missed while it was closed or the computer was cut off is passed on afterwards. Of several turns that ended meanwhile, only the last one is.
- This needs an agent that says when it is done. For others, such as Codex, the bot is told that it won't hear of that and can look with `Karas workspace read`.
- While a computer is cut off, its sessions stay listed with how long that has been, and so they do in `Karas workspace list`. What runs there may go on. Messages wait and go once it is back. The bot is told after two minutes.
- It can take about a minute until a lost connection is noticed.
- If it isn't known whether a worker was started, Karas looks for it once the computer is back, and never starts a second one. If it was never started, the bot is told.
- If that computer itself restarts, herdr-core starts the agent there again, which may begin a new conversation and not know its task anymore. The bot is told after five minutes that there is no report.
- A newly installed agent may first want to be set up in its terminal. The bot is told after a minute that the worker hasn't begun.
- What was handed out is in `jobs.json` in Karas's folder, until the session is over.
- If both folders are in the same git repository, the worker gets a branch `karas/<id>` and a folder of its own there, in `~/.local/share/karas`. All that is committed here goes along, pushed or not. What isn't committed stays, and Karas says how many files that is. `Karas workspace fetch <computer> <branch>` brings the branch back, and with `--clear` then removes it there. It only becomes a branch here: nothing is checked out, merged or pushed. At most 8 MB go at once.
- `Karas workspace exec <computer> -- <command>` runs a command there, such as the tests, for 10 minutes at most.
- A paired Mac has to have Karas open, and so does this one.

`Karas workspace tell`, `read` and `computers` are for bots to talk to sessions on any computer, and to see which can be reached.

### Archived sessions

A session below a bot that was quiet for a day is archived: its agent is quit and its row goes. That goes for its workers and for the sessions its triggers start, not for its main session. **Archived** below the bot's sessions lists them, with search. Opening one shows its conversation and starts nothing. A message or **Wake** has it go on where it was, in a new terminal. The time, and whether this happens at all, is in Settings > Conversation.

- One stays if it works, asks something, has something running in the background, has a message waiting or something you wrote and didn't send, is pinned, is open, has a side chat or an open session it started, or is in an open topic. So do sessions on other machines, and agents that can't go on with an earlier conversation.
- **Archive** in its menu does it at once, also for one that is pinned or open.
- One that still runs something stays, and its row says what when the pointer is on it. What agents only keep, such as language servers and omp's Python and JavaScript kernels at rest, doesn't count.
- What starts it again is written down before its agent is quit. If that fails, nothing is closed. If waking fails, it stays archived and what you wrote is back in the composer.
- After Karas was started, or the Mac slept, nothing is archived for 10 minutes. With several copies of Karas on the same settings, only the first one archives.
- Bots do the same with `Karas workspace archived`, `archive` and `wake`. `archive` needs an open Karas, as only that knows what you haven't sent.
- Options that a worker was started with beyond its model, effort and permissions are not kept.
- Phones don't show archived sessions.

### What a bot remembers

A bot keeps what it learned for its next sessions, in Markdown files you can read and change at any time. They are in `~/.config/karas/memory/<bot id>`; **Open folder** in the bot's editor leads there once there is something in it.

- `rules.md`: what the bot and its workers keep to.
- `lessons.md`: mistakes not to repeat, each with what happened and the dates. One that was seen on 3 dates becomes a rule. One that wasn't seen for 60 days is archived at the end of the file, unless it is about security or losing data.
- `notes/<domain>.md`: what is good to know about a repository or an area.

The bot writes there when you correct it, when it sends work back and when a piece of work is done. Your changes count from your next message on. The bot is told the rules and lessons that hold everywhere, and which domains there are. What is only on a domain it reads when it works there.

- Work on a domain goes to the bot's worker that has it, if that one is free, and otherwise to a new one. A worker is told the rules, lessons and note on its domain with its task.
- Rules about permissions or where your product is going need your word first, and so does what the bot only knows from others' messages or web pages. Karas looks for your words in the conversation. This keeps bots to their part; it isn't a security boundary.
- Text that looks like a password or key is refused. That catches the usual kinds, not all.
- A renamed bot keeps its memory. If you delete a bot, its folder stays, and a new bot doesn't get it, even with the same name. Delete the folder yourself if you don't want it anymore.
- The bot is told all of it with the first message and again once the conversation was compacted, and in between only what changed. This goes with the messages, as a changed system prompt would have the provider read the whole conversation again. Karas doesn't show it in the conversation. omp does in the terminal, below what you wrote.
- If the memory can't be read or that takes too long, the bot goes on with what was read last, or without it if it never was. The conversation says so.
- A bot without a memory works as before. A session that was open before Karas had this gets it with the next message you send from Karas.
- Nothing runs by itself: the memory only changes while a bot works, or when you change it.

`Karas memory help` has the commands. In a terminal of your own, add `--bot <name>`.

## Triggers

A trigger has a script wake a bot: from cron or launchd, a Git hook, CI on this Mac or a loop of your own. Say in `settings.jsonc` which bot, and what it is to do:

```jsonc
"triggers": [{ "name": "Deploys", "bot": "ATRI", "prompt": "See whether something is wrong." }]
```

Then `Karas trigger emit Deploys "v2.4.1 failed"` starts a session of the bot, whether or not Karas is open, or says why not. Karas has no schedules itself. [Triggers](../../docs/triggers.md) has the rest, with examples for set times, and agents read the same page with `Karas skill triggers`.

## Changes

The panel at the right shows what changed since this turn began, since the last commit, or since the session began. The turn and the session include what is committed by now. A turn lasts from your message to the next one, so what it changed can still be looked at once the agent is done.

- Karas notes how the files were when an agent starts on a message, with files Git doesn't know yet and without those it ignores. This is in `starts` beside `settings.jsonc`, readable only by you. Your index, branches, stash and files aren't touched, and no hook or filter runs.
- Of each session there are at most two such notes. They go once the session is closed, or wasn't used for 30 days. Together they take up to 512 MB, after which the folders used longest ago lose theirs.
- If that takes over 5 seconds, or there are over 20,000 files that Git doesn't know, nothing is noted. The changes then begin with the commit of that time, and the panel says so.
- Git can't tell who changed a file. If other sessions worked in the same folder, the panel names them and goes by what the agents say they edited. What a command changed, nobody says.
- Files that Git LFS or another filter takes care of are only in **Uncommitted**.

## Topics

A topic is a group chat for the few jobs in which several agents have to know what the others found. Bots start topics when a job needs one, so ask a bot for it. A topic is listed under the bot that leads it.

- A bot always leads. Only that bot, or you, can bring members in, remove them and archive the topic. Other sessions can't start topics. This keeps agents to their part; it isn't a security boundary.
- It is an inbox beside the members' work. Only an `@` wakes a member, in the one session it has: a bot in its main conversation, a worker in the session it already works in. An agent brought in by name gets a new session. The call brings that post, and one line each of up to 12 others. Members can call each other 60 times until you speak again.
- The others hear of new posts in passing: up to 8 headlines, only when there is something new, and at most every three minutes while they work. A decision is told right away. omp and Claude Code get this from a hook that Karas passes when it starts them. Codex and the others get it only with the topic commands they run.

## Remote control

Settings > Remote control lists the computers this Mac can control, and the phones and Macs that can control it.

To let a device control this Mac, choose **Show code**. A phone scans it, and on another Mac it is pasted under **Add a computer**. That device shows eight digits, which are entered here. A wrong number takes a new code. Two Macs that control each other are paired once in each direction. An ssh address in the same field adds a computer that herdr-core reaches with ssh.

- The sessions of a paired Mac are in the sidebar with its name. They are read, written to, started, renamed and closed like those here. Their terminals are only on that Mac.
- A paired Mac has to have Karas open. If the connection is lost, its sessions stay listed with since when, and Karas connects again by itself.

- Devices connect through a [DSH](https://dsh.r2049.cn) relay, which can be one of your own. It passes on what is encrypted between the two. If the relay has an account, it is needed to pair, and its password isn't kept.
- On the same network, or one that Tailscale makes, a device connects directly, and through the relay if that fails. For this Karas listens on port 47821, or another one if that is taken, once a device is paired. Only paired devices get an answer, and all of it is encrypted the same way.
- A paired phone can read, answer and rename sessions, start and close them, and change bots and topics, while Karas is open. Remove it in the same place and it is cut off at once.
- The pairings and their keys are in `phones` and `computers` beside `settings.jsonc`, readable only by you. With several copies of Karas open, devices reach the first, and only that one is connected to other Macs.

## Layout

`crates/karas-core` has what needs no window:

- `herdr`: the client of `herdr-core`, installing it, and computers reached over SSH
- `sessions`: sessions, messages on their way to them, their questions, and the archive
- `transcript`: what was said, read from the files of each agent
- `review`: comments on changes of the code and their drafts, and how the files were when turns began
- `agents`: models, hooks, skills, and the forms agents can show
- `bots`: bots, workspaces, memory, topics and triggers
- `cli`: the `workspace`, `topic` and `memory` commands
- `remote`: paired phones and computers
- `system`: settings, updates, the log, locks and languages

`crates/karas-gpui` has the app's windows and views:

- `app`: the state of the window and what is done in it, with the end-to-end tests in `app/e2e`
- `sidebar`: the sidebar, and the page of a topic
- `chat`: a conversation, the steps in it and the composer
- `content`: Markdown, formulas, diagrams, code and forms, and selecting text
- `picture`: pictures and the notes on them
- `inspector`: the panel at the right, with changes, files and the browser. What runs in a page while notes are written on it is the phone's, `mobile/src/desk/markup-page.ts`
- `terminal`: the terminal of a session
- `settings`: the settings, with the editor of bots and remote control
- `ui`: inputs, buttons, dialogs, motion, icons and the theme, for all views
- `platform`: what goes through macOS, as menus, opening files and dictation
