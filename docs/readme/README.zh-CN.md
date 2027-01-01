# Karas

[English](../../README.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas 是用来运行和管理编程智能体的 macOS 原生应用，用 Rust 和 [GPUI](https://www.gpui.rs) 编写，终端由 [libghostty](https://ghostty.org) 渲染。智能体运行在 [Herdr](https://herdr.dev) 的 `herdr-core` 里，关掉窗口也会继续工作。

- **对话或终端**：OMP、Pi、Claude Code、Codex 和 OpenCode 的会话可以当作对话来看，也可以直接用原本的终端，或者两者并排。其他智能体在终端里打开。
- **机器人和会话**：给机器人设置名字、头像和可选的基础提示词，它的会话都归在它下面。它会记住你纠正过的地方和项目里的经验，存成你可以直接改的文本文件。
- **工作区**：给会话分组，侧边栏可以只看其中一组。智能体也能用 `Karas workspace` 创建和编排工作区。
- **话题**：让几个机器人和智能体在一个群聊里一起做事。
- **富文本回复**：对话里可以显示 LaTeX、Mermaid、SVG、图片和 OpenUI 表单。
- **内置技能**：从 Karas 启动的智能体知道怎么画卡片、表单和图示，也会整理工作区和话题。每一项都能在设置里关掉。
- **侧面板**：查看会话改动的行内 diff、浏览文件，或者打开网页。在 diff 里拖选行号，就能针对这几行给智能体写意见。
- **一个配置文件**：编辑 `~/.config/karas/settings.jsonc`，保存后立即生效。界面支持简体中文和英文。

## 安装

两个 App 都在[最新的发布版](https://github.com/Rinai-R/karas/releases/latest)里：

- **Mac**（Apple 芯片）：解压 `Karas-macOS-arm64.zip`，把 Karas 拖进「应用程序」。它没有经过 Apple 公证，第一次打开会被 macOS 拦住，到「系统设置 > 隐私与安全性」里允许即可。之后它会自动更新。
- **安卓**：安装 `Karas-Android.apk`，再到 Mac 上的「设置 > 手机」里配对。Karas 开着时，配对过的手机可以查看和回复会话，管理机器人和话题。

iPhone 版还不能安装，在模拟器里编译运行的方法见 [`mobile`](../../mobile/README.md)。

会话运行在 [Herdr](https://herdr.dev) 的 `herdr-core` 里：Karas 会自动启动它，没装的话可以在 Karas 里一键安装。

## 编译

你需要一台装有 Xcode Command Line Tools 和 [rustup](https://rustup.rs) 的 Mac。

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh install
open /Applications/Karas.app
```

开发方法、配置项和 `workspace` 命令见 [`native/karas-gpui`](../../native/karas-gpui/README.md)。

[安全政策](../../.github/SECURITY.md) · [MIT 许可证](../../LICENSE)
