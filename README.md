# Karas

[简体中文](docs/readme/README.zh-CN.md) · [日本語](docs/readme/README.ja.md) · [한국어](docs/readme/README.ko.md) · [Español](docs/readme/README.es.md) · [Français](docs/readme/README.fr.md) · [Português](docs/readme/README.pt.md) · [Türkçe](docs/readme/README.tr.md) · [Русский](docs/readme/README.ru.md) · [Українська](docs/readme/README.uk.md)

Karas is a desktop workspace for coding agents on macOS, Windows and Linux. Give a bot a recurring job, bring other agents into a Topic, and review the resulting Git diffs beside the conversation. Karas uses a local profile. Each agent uses its own provider credentials and [data policy](docs/site/content/docs/telemetry.mdx).

## Get Karas

[GitHub Releases](https://github.com/Rinai-R/karas/releases) uses the planned repository name `Rinai-R/karas`. Until the rename, use the **Releases** tab and clone URL on the current repository. Existing checkouts can keep their directory name.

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

[Self-signed builds and CI secrets](docs/development.md#self-signed-releases) · [Documentation](docs/site/content/docs/index.mdx) · [Contributing](.github/CONTRIBUTING.md) · [Security](.github/SECURITY.md) · [MIT license](LICENSE)
