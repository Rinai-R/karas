# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas は、コーディングエージェントを実行・管理するための macOS ネイティブアプリです。Rust と [GPUI](https://www.gpui.rs) で書かれ、ターミナルの描画には [libghostty](https://ghostty.org) を使います。エージェントは [Herdr](https://herdr.dev) の `herdr-core` で動くため、ウィンドウを閉じても作業は続きます。

OMP、Pi、Claude Code、Codex、OpenCode のセッションは、会話として読むことも、ターミナルで操作することもできます。両方を並べて表示することもできます。画面の言語は英語と簡体字中国語です。

## ビルドと起動

パッケージ版はまだありません。Xcode Command Line Tools と [rustup](https://rustup.rs) を入れた Mac が必要です。`herdr-core` は Karas が起動し、入っていなければ Karas からインストールできます。

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh install
open /Applications/Karas.app
```

スマートフォンとのペアリングとリモート操作にはまだ対応していません。

[開発と設定（英語）](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
