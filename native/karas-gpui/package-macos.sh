#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --bin Karas
app=dist/Karas.app
rm -rf "$app" dist/Karas-macOS-*.zip
mkdir -p "$app/Contents/"{MacOS,Resources}
cp "${CARGO_TARGET_DIR:-target}/release/Karas" "$app/Contents/MacOS/Karas"
cp assets/app-icon/Karas.icns "$app/Contents/Resources/Karas.icns"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Karas</string>
  <key>CFBundleDisplayName</key><string>Karas</string>
  <key>CFBundleIdentifier</key><string>cn.rinai.karas.gpui</string>
  <key>CFBundleExecutable</key><string>Karas</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.3.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleIconFile</key><string>Karas</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Karas listens while you dictate a message.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Karas turns what you dictate into text.</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>cn.rinai.karas.gpui</string>
      <key>CFBundleURLSchemes</key>
      <array>
        <string>karas</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app" || true
ditto -c -k --keepParent "$app" "dist/Karas-macOS-$(uname -m).zip"
unzip -tq "dist/Karas-macOS-$(uname -m).zip"
ls -lh "$app/Contents/MacOS/Karas" "dist/Karas-macOS-$(uname -m).zip"
