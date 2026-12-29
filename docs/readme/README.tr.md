# Karas

[English](../../README.md) · [中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Português](README.pt.md) · [Русский](README.ru.md) · [Українська](README.uk.md)

Karas, kodlama ajanlarını çalıştırmak ve yönetmek için yerel bir macOS uygulamasıdır. Rust ve [GPUI](https://www.gpui.rs) ile yazılmıştır, terminalleri [libghostty](https://ghostty.org) ile çizer. Ajanlar [Herdr](https://herdr.dev)'ın `herdr-core` bileşeninde çalışır, bu yüzden pencereyi kapattığınızda da çalışmayı sürdürür.

OMP, Pi, Claude Code, Codex ve OpenCode oturumlarını sohbet olarak okuyabilir, kendi terminallerinde kullanabilir veya ikisini yan yana görebilirsiniz. Arayüz İngilizce ve Basitleştirilmiş Çince olarak sunulur.

## Derleme ve çalıştırma

Henüz paketlenmiş bir sürüm yok. Xcode Command Line Tools ve [rustup](https://rustup.rs) kurulu bir Mac gerekir. Karas `herdr-core`'u başlatır, yüklü değilse yüklemeyi önerir.

```bash
git clone https://github.com/Rinai-R/karas.git
cd karas/native/karas-gpui
./package-macos.sh install
open /Applications/Karas.app
```

Telefon eşleştirme ve uzaktan kontrol henüz desteklenmiyor.

[Geliştirme ve ayarlar (İngilizce)](../../native/karas-gpui/README.md) · [MIT](../../LICENSE)
