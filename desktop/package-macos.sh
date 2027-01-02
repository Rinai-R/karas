#!/usr/bin/env bash
# Builds the app into dist/.
#
#   ./package-macos.sh          Karas, a zip of it for updates and a dmg to install it from
#   ./package-macos.sh install  the same, then puts it in /Applications
#   ./package-macos.sh dev      Karas Dev, which has its own settings and runs beside Karas
#
# KARAS_SIGN_IDENTITY names the certificate to sign with. Only an app signed with one updates
# itself, to versions signed with the same.
set -euo pipefail
cd "$(dirname "$0")"
kind=${1:-stable}
case "$kind" in
  stable | install) name=Karas id=cn.rinai.karas.gpui scheme=karas; export KARAS_STABLE=1 ;;
  dev) name="Karas Dev" id=cn.rinai.karas.gpui.dev scheme=karas-dev; unset KARAS_STABLE ;;
  *) echo "usage: $0 [dev|install]" >&2; exit 2 ;;
esac
register=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)

# Ahead of the build, so that a Mac without the right Python hears of it at once.
if [ "$kind" = stable ]; then
  python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))' ||
    { echo "The dmg needs Python 3.11 or newer as python3" >&2; exit 1; }
  dmgbuild="${CARGO_TARGET_DIR:-target}/dmgbuild"
  python3 -m venv --clear "$dmgbuild"
  "$dmgbuild/bin/pip" install -q --disable-pip-version-check --only-binary :all: --require-hashes \
    -r assets/dmg/requirements.txt
fi

cargo build --release --bin Karas
app="dist/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/"{MacOS,Resources}
cp "${CARGO_TARGET_DIR:-target}/release/Karas" "$app/Contents/MacOS/Karas"
cp assets/app-icon/Karas.icns "$app/Contents/Resources/Karas.icns"
mkdir "$app/Contents/Resources/syntaxes"
cp assets/syntaxes/{README.md,LICENSE-TypeScript.txt} "$app/Contents/Resources/syntaxes/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleExecutable</key><string>Karas</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleIconFile</key><string>Karas</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Karas listens while you dictate a message.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Karas turns what you dictate into text.</string>
  <key>NSLocalNetworkUsageDescription</key><string>Karas connects to your other computers and phones on the same network.</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>$id</string>
      <key>CFBundleURLSchemes</key>
      <array>
        <string>$scheme</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --timestamp=none --sign "${KARAS_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict "$app"

case "$kind" in
  dev)
    "$register" -f "$app" || true
    ls -lh "$app/Contents/MacOS/Karas"
    ;;
  stable)
    "$register" -f "$app" || true
    zip="dist/Karas-macOS-$(uname -m).zip"
    dmg="${zip%.zip}.dmg"
    rm -f dist/Karas-macOS-*.{zip,dmg}
    ditto -c -k --keepParent "$app" "$zip"
    unzip -tq "$zip"
    # Not signed: without notarization, macOS blocks a signed dmg as well as the app in it.
    "$dmgbuild/bin/dmgbuild" -s assets/dmg/layout.json Karas "$dmg"
    ls -lh "$app/Contents/MacOS/Karas" "$zip" "$dmg"
    ;;
  install)
    # Swapped by renaming, so a Karas that is open keeps running until it is quit. Its files have to
    # stay until then, or macOS opens no file dialog for it. A later install removes them. If they
    # were put aside before, it doesn't run from the installed one.
    installed=/Applications/Karas.app
    aside=${installed%/*}/.karas-open
    for left in "$aside"-*; do
      kill -0 "${left##*-}" 2>/dev/null || rm -rf "$left"
    done
    rm -rf "$installed.new" "$installed.old"
    ditto "$app" "$installed.new"
    [ ! -e "$installed" ] || mv "$installed" "$installed.old"
    mv "$installed.new" "$installed"
    running=$(pgrep -xf "$installed/Contents/MacOS/Karas" | head -1 || true)
    if [ -n "$running" ] && [ -e "$installed.old" ] && [ ! -e "$aside-$running" ]; then
      mkdir "$aside-$running"
      mv "$installed.old" "$aside-$running/Karas.app"
    fi
    rm -rf "$installed.old"
    # The same app twice: opening Karas has to mean the installed one.
    "$register" -u "$PWD/$app" || true
    "$register" -f "$installed" || true
    ls -lh "$installed/Contents/MacOS/Karas"
    ;;
esac
