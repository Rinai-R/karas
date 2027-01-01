# Karas

[简体中文](docs/readme/README.zh-CN.md) · [日本語](docs/readme/README.ja.md) · [한국어](docs/readme/README.ko.md) · [Español](docs/readme/README.es.md) · [Français](docs/readme/README.fr.md) · [Português](docs/readme/README.pt.md) · [Türkçe](docs/readme/README.tr.md) · [Русский](docs/readme/README.ru.md) · [Українська](docs/readme/README.uk.md)

Karas is a native macOS app for running and managing coding agents. It is written in Rust with [GPUI](https://www.gpui.rs) and draws terminals with [libghostty](https://ghostty.org). Agents run in [Herdr](https://herdr.dev)'s `herdr-core`, so they keep working after you close the window.

- **Chat or terminal.** Read an OMP, Pi, Claude Code, Codex or OpenCode session as a conversation, use its real terminal, or show both side by side. Other agents open in their terminal.
- **Bots and chats.** Give a bot a name, a picture and an optional base prompt, and keep its sessions under it. It remembers what you corrected and what it learned about your projects, in text files you can edit.
- **Workspaces.** Group sessions, and have the sidebar show one group at a time. Agents can create and arrange workspaces too, with `Karas workspace`.
- **Topics.** Let several bots and agents work on one thing together in a group chat.
- **Rich replies.** Conversations show LaTeX, Mermaid, SVG, images and OpenUI forms.
- **Built-in skills.** Agents started from Karas know how to show cards, forms and diagrams, and how to arrange workspaces and topics. Each skill can be turned off in the settings.
- **Side panel.** Review a session's changes as inline diffs, browse its files or open a web page. Drag over line numbers in a diff to write about those lines to the agent.
- **One settings file.** Edit `~/.config/karas/settings.jsonc` and the app updates as you save. The interface is in English and Simplified Chinese.

## Install

Both apps are in the [latest release](https://github.com/Rinai-R/karas/releases/latest):

- **Mac** with Apple silicon: unzip `Karas-macOS-arm64.zip` and move Karas to Applications. It isn't notarized by Apple, so the first time macOS refuses to open it: allow it in System Settings > Privacy & Security. From then on it updates itself.
- **Android**: install `Karas-Android.apk`, then pair it in Settings > Phones on the Mac. A paired phone can read and answer sessions and manage bots and topics while Karas is open.

There is no iPhone app to install yet. [`mobile`](mobile/README.md) says how to build it for the simulator.

Sessions run in `herdr-core` from [Herdr](https://herdr.dev): Karas starts it, and offers to install it if it is missing.

## Build

You need a Mac with the Xcode Command Line Tools and [rustup](https://rustup.rs).

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh install
open /Applications/Karas.app
```

See [`native/karas-gpui`](native/karas-gpui/README.md) for development, settings and the `workspace` command.

[Security](.github/SECURITY.md) · [MIT license](LICENSE)
