# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas es una aplicación nativa de macOS para ejecutar y gestionar agentes de programación. Está escrita en Rust con [GPUI](https://www.gpui.rs) y dibuja los terminales con [libghostty](https://ghostty.org). Los agentes se ejecutan en `herdr-core`, de [Herdr](https://herdr.dev), así que siguen trabajando aunque cierres la ventana.

Puedes leer las sesiones de OMP, Pi, Claude Code y Codex como una conversación, usar su terminal o ver ambas cosas en paralelo. La interfaz está en inglés y chino simplificado.

## Compilar y ejecutar

Todavía no hay una versión empaquetada. Necesitas un Mac con las Xcode Command Line Tools y [rustup](https://rustup.rs), y `herdr-core` en ejecución.

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh
open dist/Karas.app
```

La aplicación anterior, basada en Electron, está obsoleta: el desarrollo continúa solo en la versión en Rust. Esta aún no permite vincular un teléfono ni el control remoto.

[Desarrollo y configuración (en inglés)](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
