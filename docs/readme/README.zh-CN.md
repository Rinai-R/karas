# Karas

[English](../../README.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas 是面向 macOS、Windows 和 Linux 的多智能体编程工作台。把日常任务交给 Bot，在 Topic 群聊里协调分工，再对照对话审查代码改动。Karas 使用本地配置，各智能体沿用各自的认证方式和[数据处理规则](../site/content/docs/telemetry.mdx)。

## 下载安装

[GitHub Releases](https://github.com/Rinai-R/karas/releases) 链接使用计划中的仓库名 `Rinai-R/karas`。更名前请从当前仓库的 **Releases** 页面下载，克隆时使用当前仓库的地址。已有的本地目录无需改名。

| 平台                   | 自签名安装包                                       |
| ---------------------- | -------------------------------------------------- |
| Apple 芯片 Mac         | `karas-macos-arm64.dmg` 或 `karas-macos-arm64.zip` |
| Android arm64 手机伴侣 | `karas-android-arm64.apk`                          |

下载后，将文件的 SHA-256 与同一版本的 `SHA256SUMS.txt` 核对。例如，在 Mac 上运行 `shasum -a 256 karas-macos-arm64.dmg`，核对无误后再把 Karas 拖进「应用程序」。自签名版本未经过 Apple 公证。若首次打开时被拦截，确认来源可信后，在「系统设置 → 隐私与安全性」中选择「仍要打开」。

## 开始协作

1. 在运行任务的电脑上安装并配置[智能体](../site/content/docs/agents/supported.mdx)。可选 Claude Code、Codex、OMP、Pi，也可以使用通过 Agent Client Protocol（ACP）接入的 Kiro 等智能体。
2. [创建 Bot](../site/content/docs/bots/index.mdx)，给它分配固定职责，例如审查发版改动。在本地 Bot 下点 **New topic** 发起群聊，用 **Question** 提出待答问题，用 **Decision** 记录结论。
3. 添加项目，为并行任务分别创建 [Git 工作树](../site/content/docs/first-session.mdx)。在终端或 [NativeChat 对话流](../site/content/docs/agents/native-chat.mdx) 中查看工具调用和代码改动。支持内嵌可视化的会话可以直接展示 HTML 图表。OpenUI 交互卡片需要另行集成，默认不包含。

终端的浅色和深色主题默认为冰川石板（Glacier Slate）和夜幕磨砂（Obsidian Frost）。要用脚本管理工作树和终端，在「设置 → 通用」中注册 [Karas CLI](../site/content/docs/cli/overview.mdx)，保持桌面端运行，执行 `karas status --json` 查看连接状态。

## 连接手机

[安装 Android APK](../site/content/docs/android-apk.mdx) 或[自行构建 iOS / Android 客户端](../../mobile/README.md)。在桌面端「设置 → 移动端」中选择手机能访问的地址，用手机客户端扫描配对二维码。保持电脑运行，即可在手机上回复智能体、审查改动。[已配对的手机](../site/content/docs/mobile.mdx#pairing) 能访问文件并向终端发送输入，请妥善保管配对码。

## 从源码运行

安装 Node.js 24、仓库指定版本的 [pnpm](../../package.json) 和 [Bun](../../config/.bun-version)，并准备好[本机编译工具](../development.md#prerequisites)。在仓库根目录安装桌面端和移动端依赖，再启动桌面端。

```bash
pnpm install
pnpm -C mobile install --frozen-lockfile
pnpm dev
```

[自签名打包与 CI 密钥配置](../development.md#self-signed-releases) · [文档](../site/content/docs/index.mdx) · [参与贡献](../../.github/CONTRIBUTING.md) · [安全政策](../../.github/SECURITY.md) · [MIT 许可证](../../LICENSE)
