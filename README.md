# Karas

[简体中文](docs/readme/README.zh-CN.md) · [日本語](docs/readme/README.ja.md) · [한국어](docs/readme/README.ko.md) · [Español](docs/readme/README.es.md) · [Français](docs/readme/README.fr.md) · [Português](docs/readme/README.pt.md) · [Türkçe](docs/readme/README.tr.md) · [Русский](docs/readme/README.ru.md) · [Українська](docs/readme/README.uk.md)

Karas is a native macOS app for running and managing coding agents. It is written in Rust with [GPUI](https://www.gpui.rs) and draws terminals with [libghostty](https://ghostty.org). Agents run in [Herdr](https://herdr.dev)'s `herdr-core`, so they keep working after you close the window.

- **Chat or terminal.** Read an OMP, Pi, Claude Code or Codex session as a conversation, use its real terminal, or show both side by side. Other agents open in their terminal.
- **Bots and chats.** Give a bot a name, a picture and an optional base prompt, and keep its sessions under it.
- **Workspaces.** Group sessions in the sidebar. Agents can create and arrange workspaces too, with `Karas workspace`.
- **Rich replies.** Conversations show LaTeX, Mermaid, SVG, images and OpenUI forms.
- **Side panel.** Review a session's changes as inline diffs, browse its files or open a web page.
- **One settings file.** Edit `~/.config/karas/settings.jsonc` and the app updates as you save. The interface is in English and Simplified Chinese.

## Build and run

There is no packaged release yet. You need a Mac with the Xcode Command Line Tools, [rustup](https://rustup.rs) and a running `herdr-core` from [Herdr](https://herdr.dev).

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh
open dist/Karas.app
```

See [`native/karas-gpui`](native/karas-gpui/README.md) for development, settings and the `workspace` command.

## Electron app

The earlier Electron app is deprecated, and development continues only on the Rust app. Its code, which began as a fork of [stablyai/orca](https://github.com/stablyai/orca), is still in this repository. The [mobile client](mobile/README.md) and the [documentation site](docs/site/content/docs/index.mdx) were written for it. The Rust app does not support phone pairing or remote control yet.

[Security](.github/SECURITY.md) · [MIT license](LICENSE)
