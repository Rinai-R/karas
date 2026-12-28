# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas est une application macOS native pour exécuter et gérer des agents de programmation. Elle est écrite en Rust avec [GPUI](https://www.gpui.rs) et affiche les terminaux avec [libghostty](https://ghostty.org). Les agents tournent dans `herdr-core`, fourni par [Herdr](https://herdr.dev) : ils continuent donc à travailler une fois la fenêtre fermée.

Les sessions OMP, Pi, Claude Code et Codex peuvent se lire comme une conversation, s'utiliser dans leur terminal ou s'afficher des deux façons côte à côte. L'interface existe en anglais et en chinois simplifié.

## Compiler et lancer

Il n'y a pas encore de version prête à installer. Il vous faut un Mac avec les Xcode Command Line Tools et [rustup](https://rustup.rs), ainsi que `herdr-core` en cours d'exécution.

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh
open dist/Karas.app
```

L'ancienne application Electron est abandonnée : seul le développement de la version Rust se poursuit. Celle-ci ne permet pas encore l'association d'un téléphone ni le contrôle à distance.

[Développement et réglages (en anglais)](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
