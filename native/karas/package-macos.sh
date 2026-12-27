#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
app=dist/Karas.app
mkdir -p "$app/Contents/"{MacOS,Resources}
(cd desktop-native && go build -trimpath -tags mygo_noinspector -ldflags='-s -w' -o "../$app/Contents/MacOS/Karas" .)
cp ../../resources/build/icon.icns "$app/Contents/Resources/Karas.icns"
cp THIRD_PARTY_NOTICES.md "$app/Contents/Resources/THIRD_PARTY_NOTICES.md"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Karas</string>
  <key>CFBundleIdentifier</key><string>cn.rinai.karas.mygo</string>
  <key>CFBundleExecutable</key><string>Karas</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.2.0</string>
  <key>CFBundleVersion</key><string>2</string>
  <key>CFBundleIconFile</key><string>Karas</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>cn.rinai.karas.mygo</string>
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
ditto -c -k --keepParent "$app" "dist/Karas-macOS-$(uname -m).zip"
