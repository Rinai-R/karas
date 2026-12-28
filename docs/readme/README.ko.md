# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas는 코딩 에이전트를 실행하고 관리하는 macOS 네이티브 앱입니다. Rust와 [GPUI](https://www.gpui.rs)로 작성했으며 터미널은 [libghostty](https://ghostty.org)로 그립니다. 에이전트는 [Herdr](https://herdr.dev)의 `herdr-core`에서 실행되므로 창을 닫아도 작업이 계속됩니다.

OMP, Pi, Claude Code, Codex 세션을 대화로 읽거나 터미널에서 직접 사용할 수 있고, 둘을 나란히 볼 수도 있습니다. 화면 언어는 영어와 중국어 간체를 지원합니다.

## 빌드 및 실행

아직 패키지로 배포된 버전은 없습니다. Xcode Command Line Tools와 [rustup](https://rustup.rs)이 설치된 Mac, 그리고 실행 중인 `herdr-core`가 필요합니다.

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh
open dist/Karas.app
```

이전 Electron 앱은 더 이상 사용되지 않으며, 앞으로는 Rust 앱만 개발합니다. Rust 앱은 아직 휴대폰 페어링과 원격 제어를 지원하지 않습니다.

[개발 및 설정(영어)](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
