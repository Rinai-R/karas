# Karas

[简体中文](docs/readme/README.zh-CN.md) · [日本語](docs/readme/README.ja.md) · [한국어](docs/readme/README.ko.md) · [Español](docs/readme/README.es.md) · [Français](docs/readme/README.fr.md) · [Português](docs/readme/README.pt.md) · [Türkçe](docs/readme/README.tr.md) · [Русский](docs/readme/README.ru.md) · [Українська](docs/readme/README.uk.md)

Karas is a native app for macOS, Windows and Linux for running and managing coding agents. It is written in Rust with [GPUI](https://www.gpui.rs) and draws terminals with [libghostty](https://ghostty.org). Agents run in [Herdr](https://herdr.dev)'s `herdr-core`, so they keep working after you close the window.

- **Chat or terminal.** Read an OMP, Pi, Claude Code, Codex or OpenCode session as a conversation, use its real terminal, or show both side by side. Other agents open in their terminal.
- **Bots and chats.** Give a bot a name, a picture and an optional base prompt, and keep its sessions under it. It remembers what you corrected and what it learned about your projects, in text files you can edit.
- **Workspaces.** Group sessions, and have the sidebar show one group at a time. Agents can create and arrange workspaces too, with `Karas workspace`.
- **Topics.** Let several bots and agents work on one thing together in a group chat.
- **Rich replies.** Conversations show LaTeX, Mermaid, SVG, images and OpenUI forms.
- **Built-in skills.** Agents started from Karas know how to show cards, forms and diagrams, and how to arrange workspaces and topics. Each skill can be turned off in the settings.
- **Side panel.** Review a session's changes as inline diffs, browse its files or open a web page. Drag over line numbers in a diff to write about those lines to the agent.
- **One settings file.** Edit `~/.config/karas/settings.jsonc` and the app updates as you save. The interface is in English and Simplified Chinese.

## Install

The apps are in the [latest release](https://github.com/Rinai-R/karas/releases/latest):

- **Mac** with Apple silicon: open `Karas-macOS-arm64.dmg` and drag Karas to Applications. It isn't notarized by Apple, so macOS blocks it the first time you open it: go to System Settings > Privacy & Security and click Open Anyway. From then on it updates itself.
- **Windows** 10 or later on x86_64: run `Karas-Windows-x86_64.exe`. It installs for your account only. It isn't signed, so Windows may say that it protected your PC: choose More info, then Run anyway.
- **Linux** on x86_64 or aarch64, with glibc 2.35 or later and a Vulkan driver: `chmod +x` the `Karas-Linux-….AppImage` for your processor and run it. If it says that it can't be mounted, install `fuse3`, or start it with `--appimage-extract-and-run`.
- **Android**: install `Karas-Android.apk`, then pair it in Settings > Phones on the computer. A paired phone can read and answer sessions and manage bots and topics while Karas is open.

There is no iPhone app to install yet. [`mobile`](mobile/README.md) says how to build it for the simulator.

On Windows and Linux, Karas says when there is a new version and downloads it for you to install. The browser in the side panel and dictation are only on the Mac.

Sessions run in `herdr-core` from [Herdr](https://herdr.dev): Karas starts it, and offers to install it if it is missing.

## Build

On a Mac you need the Xcode Command Line Tools and [rustup](https://rustup.rs).

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/desktop
./package-macos.sh install
open /Applications/Karas.app
```

See [`desktop`](desktop/README.md) for Windows and Linux, development, settings and the `workspace` command.

[Security](.github/SECURITY.md) · [MIT license](LICENSE)
