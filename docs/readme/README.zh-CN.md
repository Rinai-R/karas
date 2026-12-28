# Karas

[English](../../README.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas 是用来运行和管理编程智能体的 macOS 原生应用，用 Rust 和 [GPUI](https://www.gpui.rs) 编写，终端由 [libghostty](https://ghostty.org) 渲染。智能体运行在 [Herdr](https://herdr.dev) 的 `herdr-core` 里，关掉窗口也会继续工作。

- **对话或终端**：OMP、Pi、Claude Code 和 Codex 的会话可以当作对话来看，也可以直接用原本的终端，或者两者并排。其他智能体在终端里打开。
- **机器人和会话**：给机器人设置名字、头像和可选的基础提示词，它的会话都归在它下面。
- **工作区**：在侧边栏给会话分组。智能体也能用 `Karas workspace` 创建和编排工作区。
- **富文本回复**：对话里可以显示 LaTeX、Mermaid、SVG、图片和 OpenUI 表单。
- **侧面板**：查看会话改动的行内 diff、浏览文件，或者打开网页。
- **一个配置文件**：编辑 `~/.config/karas/settings.jsonc`，保存后立即生效。界面支持简体中文和英文。

## 编译和运行

目前还没有打包好的发布版。你需要一台装有 Xcode Command Line Tools 和 [rustup](https://rustup.rs) 的 Mac，并且 [Herdr](https://herdr.dev) 的 `herdr-core` 正在运行。

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh
open dist/Karas.app
```

开发方法、配置项和 `workspace` 命令见 [`native/karas-gpui`](../../native/karas-gpui/README.md)。

## Electron 版

早先的 Electron 版已弃用，之后只开发 Rust 版。它的代码最初 fork 自 [stablyai/orca](https://github.com/stablyai/orca)，目前仍留在仓库里。[手机客户端](../../mobile/README.md)和[文档站](../site/content/docs/index.mdx)都是为它写的。Rust 版暂不支持手机配对和远程控制。

[安全政策](../../.github/SECURITY.md) · [MIT 许可证](../../LICENSE)
