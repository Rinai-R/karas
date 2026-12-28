# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas, kodlama ajanlarını çalıştırmak ve yönetmek için yerel bir macOS uygulamasıdır. Rust ve [GPUI](https://www.gpui.rs) ile yazılmıştır, terminalleri [libghostty](https://ghostty.org) ile çizer. Ajanlar [Herdr](https://herdr.dev)'ın `herdr-core` bileşeninde çalışır, bu yüzden pencereyi kapattığınızda da çalışmayı sürdürür.

OMP, Pi, Claude Code ve Codex oturumlarını sohbet olarak okuyabilir, kendi terminallerinde kullanabilir veya ikisini yan yana görebilirsiniz. Arayüz İngilizce ve Basitleştirilmiş Çince olarak sunulur.

## Derleme ve çalıştırma

Henüz paketlenmiş bir sürüm yok. Xcode Command Line Tools ve [rustup](https://rustup.rs) kurulu bir Mac ile çalışır durumda `herdr-core` gerekir.

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh
open dist/Karas.app
```

Önceki Electron uygulaması artık desteklenmiyor; geliştirme yalnızca Rust uygulamasında sürüyor. Rust uygulaması telefon eşleştirmeyi ve uzaktan kontrolü henüz desteklemiyor.

[Geliştirme ve ayarlar (İngilizce)](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
