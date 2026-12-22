#!/usr/bin/env bash
set -euo pipefail

umask 077
temp=$(mktemp -d "${RUNNER_TEMP:-/tmp}/karas-sign.XXXXXX")
keychain="$temp/build.keychain-db"
trusted=false
previous=()
cleanup() {
  local status=$?
  if $trusted; then
    echo 'Removing temporary code signing trust.'
    sudo -n security remove-trusted-cert -d "$temp/signing.pem" || status=1
  fi
  echo 'Restoring the keychain search list and removing the signing keychain.'
  if (( ${#previous[@]} )); then security list-keychains -d user -s "${previous[@]}" || status=1; fi
  if [[ -f "$keychain" ]]; then security delete-keychain "$keychain" || status=1; fi
  rm -rf "$temp"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 1' INT TERM

if [[ -n ${MAC_SELF_SIGNED_P12_BASE64:-}${MAC_SELF_SIGNED_P12_PASSWORD:-}${MAC_SELF_SIGNED_IDENTITY:-} ]]; then
  if [[ -z ${MAC_SELF_SIGNED_P12_BASE64:-} || -z ${MAC_SELF_SIGNED_P12_PASSWORD:-} ]]; then
    echo 'Set both MAC_SELF_SIGNED_P12_BASE64 and MAC_SELF_SIGNED_P12_PASSWORD.' >&2
    exit 1
  fi
  printf '%s' "$MAC_SELF_SIGNED_P12_BASE64" | base64 -D > "$temp/signing.p12"
else
  echo 'Using a one-time macOS signing identity. Updates can prompt for Keychain access again.'
  MAC_SELF_SIGNED_P12_PASSWORD=$(openssl rand -hex 32)
  export MAC_SELF_SIGNED_P12_PASSWORD
  openssl req -new -newkey rsa:3072 -nodes -x509 -sha256 -days 30 \
    -subj '/CN=Karas Temporary Code Signing' -keyout "$temp/key.pem" -out "$temp/cert.pem" \
    -addext 'basicConstraints=critical,CA:FALSE' -addext 'keyUsage=critical,digitalSignature' \
    -addext 'extendedKeyUsage=critical,codeSigning'
  openssl pkcs12 -export -inkey "$temp/key.pem" -in "$temp/cert.pem" -out "$temp/signing.p12" \
    -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 -passout env:MAC_SELF_SIGNED_P12_PASSWORD
fi

password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 7200 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$temp/signing.p12" -k "$keychain" -P "$MAC_SELF_SIGNED_P12_PASSWORD" -T /usr/bin/codesign
unset MAC_SELF_SIGNED_P12_BASE64 MAC_SELF_SIGNED_P12_PASSWORD
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null

CSC_NAME=$(security find-identity -p codesigning "$keychain" | awk -F '"' -v name="${MAC_SELF_SIGNED_IDENTITY:-}" '
  NF >= 3 && (!name || $2 == name) { split($1, fields, " "); print fields[2] }' | sort -u)
if [[ ! $CSC_NAME =~ ^[0-9A-Fa-f]{40}$ ]]; then
  echo 'Expected one matching macOS code signing identity in the archive.' >&2
  exit 1
fi
# electron-builder discovers only valid identities. Scope trust to code signing on disposable runners.
if [[ ${KARAS_SIGNING_RUNNER:-} == github-hosted ]]; then
  while IFS= read -r path; do previous+=("$path"); done < <(security list-keychains -d user | cut -d '"' -f2)
  security list-keychains -d user -s "$keychain" "${previous[@]}"
  security find-certificate -p "$keychain" > "$temp/signing.pem"
  # Keep the certificate in the temporary keychain instead of duplicating it in System.keychain.
  sudo -n security add-trusted-cert -d -r trustRoot -p codeSign -k "$keychain" "$temp/signing.pem"
  trusted=true
  security find-identity -v -p codesigning | grep -F "$CSC_NAME"
fi
export CSC_NAME
export KARAS_SIGNING_KEYCHAIN="$keychain"
"$@"
