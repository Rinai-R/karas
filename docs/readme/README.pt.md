# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas é um aplicativo nativo para macOS que executa e gerencia agentes de programação. É escrito em Rust com [GPUI](https://www.gpui.rs) e desenha os terminais com [libghostty](https://ghostty.org). Os agentes rodam no `herdr-core`, do [Herdr](https://herdr.dev), e continuam trabalhando depois que você fecha a janela.

Você pode ler sessões do OMP, Pi, Claude Code, Codex e OpenCode como uma conversa, usar o terminal delas ou ver os dois lado a lado. A interface está em inglês e chinês simplificado.

## Compilar e executar

Ainda não há uma versão empacotada. Você precisa de um Mac com as Xcode Command Line Tools e o [rustup](https://rustup.rs). O Karas inicia o `herdr-core` e oferece instalá-lo se ele não estiver presente.

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh install
open /Applications/Karas.app
```

O Karas ainda não oferece pareamento com celular nem controle remoto.

[Desenvolvimento e configurações (em inglês)](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
