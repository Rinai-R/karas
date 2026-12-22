#!/usr/bin/env bash
set -euo pipefail

if (( $# > 1 )) || [[ $# == 1 && $1 != --check-signing-key ]]; then
  echo 'Usage: bash mobile/scripts/build-release-apk.sh [--check-signing-key]' >&2
  exit 2
fi

secrets=(KARAS_ANDROID_KEYSTORE_BASE64 KARAS_ANDROID_KEYSTORE_PASSWORD KARAS_ANDROID_KEY_ALIAS KARAS_ANDROID_KEY_PASSWORD)
missing=()
for name in "${secrets[@]}"; do
  if [[ -z ${!name:-} ]]; then missing+=("$name"); fi
done
if (( ${#missing[@]} > 0 && ${#missing[@]} < ${#secrets[@]} )); then
  echo "Incomplete Android signing configuration. Missing ${missing[*]}" >&2
  exit 2
fi

work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/karas-android.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
export KARAS_ANDROID_KEYSTORE_PATH="$work/release.jks"
export KARAS_ANDROID_REQUIRE_RELEASE_SIGNING=true
if (( ${#missing[@]} == 0 )); then
  printf '%s' "$KARAS_ANDROID_KEYSTORE_BASE64" | base64 --decode > "$KARAS_ANDROID_KEYSTORE_PATH"
else
  echo 'Using a one-time Android signing key. Future builds cannot update this APK in place.' >&2
  KARAS_ANDROID_KEYSTORE_PASSWORD=$(openssl rand -hex 32)
  export KARAS_ANDROID_KEYSTORE_PASSWORD
  export KARAS_ANDROID_KEY_PASSWORD="$KARAS_ANDROID_KEYSTORE_PASSWORD"
  export KARAS_ANDROID_KEY_ALIAS=karas
  keytool -genkeypair -storetype JKS -keystore "$KARAS_ANDROID_KEYSTORE_PATH" \
    -storepass:env KARAS_ANDROID_KEYSTORE_PASSWORD -keypass:env KARAS_ANDROID_KEY_PASSWORD \
    -alias "$KARAS_ANDROID_KEY_ALIAS" -keyalg RSA -keysize 3072 -validity 10000 \
    -dname 'CN=Karas Android' -noprompt
fi
unset KARAS_ANDROID_KEYSTORE_BASE64

key_args=(-keystore "$KARAS_ANDROID_KEYSTORE_PATH" -storepass:env KARAS_ANDROID_KEYSTORE_PASSWORD -alias "$KARAS_ANDROID_KEY_ALIAS")
if [[ ${1:-} == --check-signing-key ]]; then
  # Exercise private-key access with both passwords without needing Gradle or an Android SDK.
  keytool -certreq "${key_args[@]}" -keypass:env KARAS_ANDROID_KEY_PASSWORD </dev/null | openssl req -verify -noout
  exit 0
fi
expected=$(keytool -exportcert "${key_args[@]}" | openssl dgst -sha256 -binary | od -An -tx1 | tr -d ' \n')
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?Set ANDROID_HOME to the Android SDK directory}}
(
  cd mobile/android
  NODE_ENV=production ./gradlew --no-daemon :app:assembleRelease -PreactNativeArchitectures=arm64-v8a
)

apk=mobile/android/app/build/outputs/apk/release/app-release.apk
signing=$("$sdk/build-tools/37.0.0/apksigner" verify --verbose --print-certs "$apk")
# Build Tools 37 labels the release certificate by scheme, separately from any source stamp.
actual=$(sed -n 's/^V3\.0 Signer: certificate SHA-256 digest: //p' <<< "$signing")
if ! grep -Fxq 'Number of signers: 1' <<< "$signing" || [[ $actual != "$expected" ]]; then
  echo 'APK signer does not match the selected Android signing certificate.' >&2
  exit 1
fi
abis=$(unzip -Z1 "$apk" | awk -F/ '$1 == "lib" && /\.so$/ {print $2}' | sort -u)
if [[ $abis != arm64-v8a ]]; then
  echo "Expected only arm64-v8a native libraries. Found [$abis]" >&2
  exit 1
fi
mkdir -p artifacts
cp "$apk" artifacts/karas-android-arm64.apk
