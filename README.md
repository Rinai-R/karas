# Karas

[简体中文](docs/readme/README.zh-CN.md) · [日本語](docs/readme/README.ja.md) · [한국어](docs/readme/README.ko.md) · [Español](docs/readme/README.es.md) · [Français](docs/readme/README.fr.md) · [Português](docs/readme/README.pt.md) · [Türkçe](docs/readme/README.tr.md) · [Русский](docs/readme/README.ru.md) · [Українська](docs/readme/README.uk.md)

Karas is a desktop workspace for coding agents on macOS, Windows and Linux. Give a bot a recurring job, bring other agents into a Topic, and review the resulting Git diffs beside the conversation. Karas uses a local profile. Each agent uses its own provider credentials and [data policy](docs/site/content/docs/telemetry.mdx).

## Get Karas

Download the package for your platform from [GitHub Releases](https://github.com/Rinai-R/karas/releases).

| Platform                | Self-signed package                                |
| ----------------------- | -------------------------------------------------- |
| Apple silicon Mac       | `karas-macos-arm64.dmg` or `karas-macos-arm64.zip` |
| Android arm64 companion | `karas-android-arm64.apk`                          |

Check the file's SHA-256 against `SHA256SUMS.txt` from the same release. On macOS, run `shasum -a 256 karas-macos-arm64.dmg` for the disk image, then copy Karas to Applications. The app is not Apple-notarized. If macOS blocks a build you trust, try opening it once, then use **System Settings → Privacy & Security → Open Anyway**.

## Start a task

1. Install and authenticate a [supported agent](docs/site/content/docs/agents/supported.mdx) on the machine where it will run. Choices include Claude Code, Codex, OMP, Pi and agents using the Agent Client Protocol (ACP), such as Kiro.
2. Create a [bot](docs/site/content/docs/bots/index.mdx) for a role such as release reviewer. Under a local bot, choose **New topic** for a group chat. Use **Question** and **Decision** to keep track of what needs an answer.
3. For code changes, add a project and give each parallel task a [Git worktree](docs/site/content/docs/first-session.mdx). Use the terminal or [NativeChat](docs/site/content/docs/agents/native-chat.mdx) to follow tool calls and review changes. Supported chats can show inline HTML charts and diagrams. Interactive OpenUI cards require a separate, optional integration.

The light and dark terminal themes default to **Glacier Slate** and **Obsidian Frost**. For scripts, register the [Karas CLI](docs/site/content/docs/cli/overview.mdx) under **Settings → General** and run `karas status --json` while Karas is running.

## Pair a phone

[Install the Android APK](docs/site/content/docs/android-apk.mdx) or [build the iOS or Android client](mobile/README.md). In **Settings → Mobile** on the desktop, select a reachable address and scan the pairing QR code in the phone app. Keep the host running to reply to agents and review diffs. Keep the code private. A [paired phone](docs/site/content/docs/mobile.mdx#pairing) can access files and send terminal input.

## Run from source

Install Node.js 24, [pnpm](package.json), [Bun](config/.bun-version) and the [native build tools](docs/development.md#prerequisites). From the checkout root, install both sets of dependencies and start the desktop app.

```bash
pnpm install
pnpm -C mobile install --frozen-lockfile
pnpm dev
```

### MyGo desktop and mobile clients

The separate [MyGo app](native/karas) uses `herdr-core` and your installed agent CLIs. Install Go 1.27.3, Bun, Node.js 22.4 or newer and `herdr-core` on `PATH`. From the checkout root, run these commands in a terminal.

```bash
cd native/karas
npm ci
npm run desktop
```

On macOS, `npm run macos` builds `dist/Karas.app` and an ad hoc signed ZIP. The app uses the installed `herdr-core`, Node.js and agent binaries. The first launch starts in the current folder or your home folder. Use `-workspace` and `-data` to select a different initial folder and profile.

Click the pencil button at the top of the sidebar (or press Command+N on macOS / Ctrl+N elsewhere) to open the new-session popover menu with Terminal, installed agents, other workspaces and **New workspace…**. To create a worker for a bot, use the plus button on the bot’s row.

Click the model name in the composer to pick a launch model. In an idle OMP, pi, Claude Code or Codex chat, click the model under the composer to request a switch on the running terminal. OMP uses `/switch` for a temporary selection. The other supported agents use `/model`. The displayed name follows the transcript. If an agent needs confirmation, check **Terminal**. The GUI keeps your unsent draft. OpenCode only offers launch selection.

The desktop sidebar automatically lists live terminals from the local Herdr core, including those started outside Karas. GUI and Terminal share the running process. On macOS and Linux, Karas can read a supported agent's open conversation log when the process, session ID and working directory identify it. An empty bot chat keeps its overview until the first message. If an external session has no linked conversation log, select **Show terminal** to inspect its output. Externally started sessions stay local by default. Choose **Allow paired devices…** in a session's menu to grant access to that terminal and its workspace files. Closing Karas disconnects phones and leaves the core running.

Exiting a standalone shell returns to the prior conversation. A shell opened in the terminal panel closes its own tab on exit. Finished agent chats retain their transcripts. Zoom terminal text with Command and plus, minus or zero on macOS, or Ctrl and the same keys elsewhere.

Use **Quote** on a message to attach its text or a selected passage to your draft. You can add several passages, remove them individually or jump back to the source. The agent receives Markdown quotes followed by the question. The sending window remembers the selected paragraph when a passage occurs more than once. After a reload, Karas looks for the nearest matching message in the loaded history.

Returning to the same conversation restores your draft and reading position, including paragraphs below images and diagrams. Earlier pages stay loaded while the current log still overlaps the messages you have read.

GUI replies render Markdown, highlighted code, tables and KaTeX with local fonts. Mermaid and SVG diagrams render offline. Choose **Source** to inspect the original code, **Expand** to pan and zoom, or the copy button to copy the source. Unfinished or invalid diagrams show their code. Remote images remain links. PNG, JPEG, GIF and WebP transcript attachments up to 6 MiB open in a local preview. Assistant replies can also show workspace images from Markdown or quoted `<img>` tags. Relative file links open the workspace panel. For binaries and large files, the desktop can reveal the file in the system file manager. Close a preview with Escape, the backdrop, the close button or Android Back to return to the same reading position. Terminal and composer pastes discard Kitty image placeholder cells while keeping the surrounding text.

Hover over the right-hand turn markers to preview a prompt and any loaded reply. Click to jump across pages. Long JSONL conversations retain the titles of earlier prompts. OMP text exports load a window around the selected turn. Use **Load later messages** to continue from there. Command+Option+Up or Down on macOS and Ctrl+Alt+Up or Down elsewhere move between turns. Find keeps the selected occurrence when you load earlier messages.

Ask a newly launched OMP or pi session for **OpenUI** to include the [Karas card format](resources/native-chat-visuals/skills/karas-openui/SKILL.md) in the model request. The GUI renders this component set from assistant `openui` blocks and shows the source when a card fails validation. Inspect chart data or switch tabs locally. Each named form submits independently to the same live chat. Standalone buttons on a card share one choice. The transcript restores submitted values when reopened. Unsent fields stay in memory. Keep secrets out of forms. Streaming and archived cards cannot send input.

The desktop host uses [Alma’s transcript parsers](native/karas/internal/transcript/alma) for OMP, pi, Claude Code, Codex and OpenCode. It follows the selected conversation and pushes changed entries over MyGo or the paired relay. **Load earlier messages** pages back through JSONL history. The OpenCode view reads the latest 500 entries from the launch database. The GUI shows agent-provided reasoning summaries and omits private reasoning.

Expand an activity group to inspect commands, numbered edits or tasks. OMP Bash steps and elapsed times come from its execution trace. Newly launched OMP sessions can report the running step through the Karas extension. Older sessions show the steps available in their saved results. A background job may report only a total. Select an agent card to inspect its prompt, report or linked child log. Claude Code output files are read only from the linked session’s task directory. Permission choices are rechecked against the terminal before sending keys.

To link a local OMP text export, run the desktop executable with `-workspace <local-folder> -link-omp-history <directory-containing-INDEX.md>`. Add `-feishu-chat <chat-id>` to index references to a Feishu chat and `-feishu-omp <id1,id2>` for associated native OMP sessions in that workspace. The command stores local paths, session IDs, source flags and message offsets in `omp-history.json` and exits. Repeat the command with the same options to refresh the export. Restart Karas to load the new index.

Open **… → Past chats** beside the computer name on the desktop. Search by title, project or session ID. **Lark CLI sessions** shows explicitly linked OMP sessions. **Open in Herdr** reuses the foreground process holding the verified log. **My Feishu replies** finds owner replies marked by msg-router. **CLI chat mentions** finds references to the specified chat in either role. **Feishu inbox** and **Router tasks** identify incoming notifications and routed work. These categories can overlap across branches. In a text preview, the reply and mention buttons move backward through matches. A preview never starts an agent or contacts Feishu.

**Resume in Herdr** reopens a matching native OMP session after checking its lease and working directory. **New OMP with draft** starts a separate terminal for a text export and prepares a short editable excerpt ending at the selected match or the latest message. Review the draft before sending. The index and previews stay on this computer. New history terminals are private until explicitly shared.

Open **Settings → Edit configuration** to edit `~/.config/karas/settings.jsonc`. The clock opens a read-only preview of up to 20 prior distinct valid versions. Restore writes the selected version and keeps the previous one available. Desktop history lives in `settings-history.json` beside the configuration. Phone settings and history stay in the phone’s secure storage. Keep credentials out of configuration files.

Build Android with `npm run android` using JDK 17, Android SDK platform 35 and build-tools 35.0.0, with `JAVA_HOME` and `ANDROID_HOME` set. Install `dist/Karas-debug.apk` on a test device. For iOS, run `npm run build` and open `mobile/ios/Karas.xcodeproj` in Xcode.

In **Settings → Devices & Remote**, choose DSH Remote or Alma, set the relay origin, enable access and select **Add device**. Scan the private link or paste it in Karas Mobile. Confirm the phone’s eight digits on the desktop. A paired device can read files and control terminals. Revoke access from that computer. The public Alma service needs `KARAS_ALMA_TOKEN`. For a DSH server that requires an account, set `KARAS_DSH_ORIGIN` to its exact origin and `KARAS_DSH_TOKEN` to its account bearer in the desktop environment. Use HTTPS for remote services. Loopback HTTP is supported for debug builds.

`KARAS_BACKGROUND_LAUNCH=1 npm run e2e` runs the isolated MyGo journey in Chrome with `herdr-core` and `omp` and requires no provider login. It checks workspace links, image and diagram previews, focus and scroll after closing, SVG row reuse, folded tools, delayed prompt echoes, cross-page navigation, streaming cards, form validation, duplicate submissions across clients and submitted values after reload. To run the same journey in WebKit, install the matching browser with `npx playwright-core install webkit` and set `KARAS_E2E_WEBKIT=1`.

To include both relay journeys, install the debug APK on a dedicated, unpaired Android emulator, set `KARAS_ANDROID_SERIAL` to its serial and put `adb` on `PATH`. Start accountless local DSH and Alma relays on ports 18163 and 18164, or override `KARAS_DSH_PORT` and `KARAS_ALMA_PORT`.

[Self-signed builds and CI secrets](docs/development.md#self-signed-releases) · [Documentation](docs/site/content/docs/index.mdx) · [Contributing](.github/CONTRIBUTING.md) · [Security](.github/SECURITY.md) · [MIT license](LICENSE)
