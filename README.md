<!-- Karas logo -->

# Karas

[中文](docs/readme/README.zh-CN.md) · [日本語](docs/readme/README.ja.md) · [한국어](docs/readme/README.ko.md) · [Español](docs/readme/README.es.md) · [Français](docs/readme/README.fr.md) · [Português](docs/readme/README.pt.md) · [Türkçe](docs/readme/README.tr.md) · [Русский](docs/readme/README.ru.md) · [Українська](docs/readme/README.uk.md)

Karas is a desktop workspace for coding agents on macOS, Windows and Linux. Run Claude Code in one Git worktree and Codex in another, then review each diff beside the terminal or chat that produced it. Choose **Glacier Slate** or **Night Frost** for the desktop.

## Work with agents

- Give each task its own [worktree](docs/site/content/docs/model/worktrees.mdx). Open the browser beside a running agent and [annotate changed lines](docs/site/content/docs/review/annotate-ai-diff.mdx) when you need a revision.
- Give a [bot](docs/site/content/docs/bots/index.mdx) a recurring job. Use **Topics** to bring participants into one conversation, track decisions and answer open questions.
- Run work on a machine you control over [SSH](docs/site/content/docs/ssh.mdx) or pair a [remote server](docs/site/content/docs/remote-servers.mdx). The [Karas CLI](docs/site/content/docs/cli/overview.mdx) can create worktrees and launch workers from scripts.

## Run the desktop from source

Install Node.js 24, the pnpm version in [package.json](package.json) and the [pinned Bun version](config/.bun-version). Check the [platform prerequisites](docs/development.md#prerequisites) for native modules. From the repository root, run

```bash
pnpm install
pnpm dev
```

Add a project and select an [agent](docs/site/content/docs/agents/supported.mdx) you have installed and authenticated. The [first session guide](docs/site/content/docs/first-session.mdx) walks through parallel work.

## Connect a phone

Build the [iOS or Android companion](mobile/README.md). In **Settings → Mobile**, choose a reachable host address and scan the pairing QR code with your phone. Keep the code private. Pairing grants access to files and terminal input.

For access across networks, enable remote access and confirm the code shown on your phone. Karas prefers a direct connection and can relay encrypted traffic when the peers cannot reach each other. Keep the host running to reply to agents, inspect terminal output and review diffs from your phone.

[Documentation](docs/site/content/docs/index.mdx) · [Development](docs/development.md) · [Contributing](.github/CONTRIBUTING.md) · [Security](.github/SECURITY.md) · [MIT license](LICENSE)
