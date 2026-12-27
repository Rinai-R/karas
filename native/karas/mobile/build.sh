#!/usr/bin/env bash
# Run after the shared web build. Requires JDK 17, Android SDK 35, build-tools 35.0.0, curl, unzip and zip.
set -euo pipefail
umask 077
cd "$(dirname "$0")"
root=$(cd .. && pwd)
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
: "${sdk:?Set ANDROID_HOME to an Android SDK with platform 35 and build-tools 35.0.0}"
: "${JAVA_HOME:?Set JAVA_HOME to a JDK 17 installation}"
export PATH="$JAVA_HOME/bin:$PATH" JAVA_TOOL_OPTIONS="${JAVA_TOOL_OPTIONS:-} -Djava.awt.headless=true"
tools="$sdk/build-tools/35.0.0"
platform="$sdk/platforms/android-35/android.jar"
cache=${KARAS_ANDROID_CACHE:-"$sdk/karas-deps"}
mode=${1:-debug}
case "$mode" in
  debug) ;;
  release)
    : "${KARAS_KEYSTORE:?Set release keystore path}" "${KARAS_KEY_ALIAS:?Set release key alias}"
    : "${KARAS_STORE_PASS:?Set release store password}" "${KARAS_KEY_PASS:?Set release key password}"
    ;;
  *) echo 'Usage: mobile/build.sh [debug|release]' >&2; exit 2 ;;
esac
[[ -s "$root/dist/web/index.html" ]] || { echo 'Build dist/web/index.html before packaging Karas.' >&2; exit 1; }
[[ -x "$tools/aapt2" && -f "$platform" && -x "$JAVA_HOME/bin/javac" ]] || { echo 'Incomplete Android SDK or JDK' >&2; exit 1; }
mkdir -p "$cache"
work=$(mktemp -d "${TMPDIR:-/tmp}/karas-android.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work"/{assets,lib,classes,gen,dex}
cp -R android/res "$work/res"
cp -R "$root/dist/web" "$work/assets/web"
mkdir -p "$work/res/drawable-nodpi"
cp "$root/../../mobile/assets/adaptive-icon.png" "$work/res/drawable-nodpi/karas.png"

while read -r sha url; do
  name=${url##*/}
  artifact="$cache/$name"
  if [[ ! -f "$artifact" ]]; then
    curl -fsSL --proto '=https' --proto-redir '=https' "$url" -o "$work/$name"
    printf '%s  %s\n' "$sha" "$work/$name" | shasum -a 256 -c -
    mv "$work/$name" "$artifact"
  else
    printf '%s  %s\n' "$sha" "$artifact" | shasum -a 256 -c -
  fi
  case "$name" in
    r8-*.jar) compiler="$artifact" ;;
    *.jar) ln -s "$artifact" "$work/lib/$name" ;;
    *.aar) unzip -p "$artifact" classes.jar > "$work/lib/${name%.aar}.jar" ;;
  esac
done < android/artifacts.lock
unzip -p "$cache"/startup-runtime-1.2.0.aar res/values/values.xml > "$work/res/values/startup.xml"
unzip -p "$cache"/okhttp-android-5.3.2.aar assets/PublicSuffixDatabase.list > "$work/assets/PublicSuffixDatabase.list"
{
  echo 'OkHttp and Okio (Block, Inc.), Kotlin and annotations (JetBrains), AndroidX (Android Open Source Project)'
  unzip -p "$cache"/startup-runtime-1.2.0.aar 'META-INF/*/LICENSE.txt'
} > "$work/assets/Android-Notices.txt"

link_args=(--manifest android/AndroidManifest.xml -I "$platform" -A "$work/assets" --java "$work/gen" --extra-packages androidx.startup)
if [[ $mode == debug ]]; then
  link_args+=(--debug-mode)
  cp android/debug/network.xml "$work/res/xml/network.xml"
  if [[ ! -f "$cache/debug.p12" ]]; then
    keytool -genkeypair -keystore "$cache/debug.p12" -storetype PKCS12 -alias androiddebugkey \
      -keyalg RSA -keysize 2048 -validity 10000 -storepass android -keypass android -dname 'CN=Karas Debug'
  fi
  signing=(--ks "$cache/debug.p12" --ks-key-alias androiddebugkey --ks-pass pass:android)
else
  signing=(--ks "$KARAS_KEYSTORE" --ks-key-alias "$KARAS_KEY_ALIAS" --ks-pass env:KARAS_STORE_PASS --key-pass env:KARAS_KEY_PASS)
fi
"$tools/aapt2" compile --dir "$work/res" -o "$work/resources.zip"
"$tools/aapt2" link "${link_args[@]}" -o "$work/base.apk" "$work/resources.zip"
javac -encoding UTF-8 -source 8 -target 8 -bootclasspath "$platform:$tools/core-lambda-stubs.jar" \
  -classpath "$work/lib/*" -d "$work/classes" android/src/*.java \
  "$work/gen/cn/rinai/karas/mygo/R.java" "$work/gen/androidx/startup/R.java"
java -cp "$compiler" com.android.tools.r8.D8 --min-api 26 --lib "$platform" --output "$work/dex" "$work/lib"/*.jar "$work/classes"/*/*/*.class "$work/classes"/cn/rinai/karas/mygo/*.class
(cd "$work/dex" && zip -q -0 "$work/base.apk" classes*.dex)
"$tools/zipalign" -f 4 "$work/base.apk" "$work/aligned.apk"
"$tools/apksigner" sign "${signing[@]}" --v4-signing-enabled false --out "$work/Karas.apk" "$work/aligned.apk"
"$tools/apksigner" verify "$work/Karas.apk"
output="$root/dist/Karas-$mode.apk"
mv "$work/Karas.apk" "$output"
printf '%s\n' "$output"
