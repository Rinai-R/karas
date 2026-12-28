# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md)

Karas — нативний застосунок для macOS, у якому можна запускати агентів для програмування й керувати ними. Його написано на Rust з використанням [GPUI](https://www.gpui.rs), а термінали він відображає за допомогою [libghostty](https://ghostty.org). Агенти працюють у `herdr-core` з [Herdr](https://herdr.dev), тож продовжують роботу й після закриття вікна.

Сесії OMP, Pi, Claude Code і Codex можна читати як розмову, відкривати в терміналі або показувати обидва вигляди поруч. Інтерфейс доступний англійською та спрощеною китайською.

## Збірка та запуск

Готових збірок поки немає. Потрібен Mac із Xcode Command Line Tools і [rustup](https://rustup.rs), а також запущений `herdr-core`.

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh
open dist/Karas.app
```

Попередній застосунок на Electron більше не підтримується, розвивається лише версія на Rust. Підключення телефона та віддалене керування в ній поки не підтримуються.

[Розробка й налаштування (англійською)](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
