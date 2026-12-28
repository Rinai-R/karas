# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Українська](README.uk.md)

Karas — нативное приложение для macOS, в котором можно запускать агентов для программирования и управлять ими. Оно написано на Rust с использованием [GPUI](https://www.gpui.rs), а терминалы отображает с помощью [libghostty](https://ghostty.org). Агенты работают в `herdr-core` из [Herdr](https://herdr.dev), поэтому продолжают работу и после закрытия окна.

Сессии OMP, Pi, Claude Code и Codex можно читать как переписку, открывать в терминале или показывать оба вида рядом. Интерфейс доступен на английском и упрощённом китайском.

## Сборка и запуск

Готовых сборок пока нет. Нужен Mac с Xcode Command Line Tools и [rustup](https://rustup.rs), а также запущенный `herdr-core`.

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh
open dist/Karas.app
```

Прежнее приложение на Electron больше не поддерживается, развивается только версия на Rust. Подключение телефона и удалённое управление в ней пока не поддерживаются.

[Разработка и настройки (на английском)](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
