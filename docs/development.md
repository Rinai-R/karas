# Develop and package Karas

## Prerequisites

Use Node.js 24, the pnpm version in [`package.json`](../package.json) and the Bun version in [`config/.bun-version`](../config/.bun-version). The desktop builds native modules, including `node-pty`.

- On macOS, install Xcode Command Line Tools with `xcode-select --install`. Packaging also needs Swift 6, Rust, and OpenSSL 3.
- On Windows, install Python 3 and Visual Studio Build Tools with **Desktop development with C++**. If Corepack cannot write to Program Files, install the pinned pnpm with npm.
- On Linux, install Python 3, a C++20 toolchain, Electron libraries, and Xvfb for headless desktop tests. The [Wayland clipboard helper](../native/wayland-clipboard/README.md#building-and-testing) needs Docker for packaging.

On Ubuntu 24.04 or Debian 13, run

```bash
sudo apt-get update
sudo apt-get install -y build-essential python3 xvfb libgtk-3-0 libnss3 libgbm1 libasound2t64
```

## Start a development session

Clone [Karas](https://github.com/Rinai-R/karas). Until the rename, use the clone URL from **Code** in the current repository. Run these commands from the repository root.

```bash
pnpm install --frozen-lockfile
pnpm -C mobile install --frozen-lockfile
pnpm dev
```

The root install builds the workspace packages. The separate mobile install generates terminal, math, and locale assets and unpacks the native sodium library. Keep its lifecycle scripts enabled. Desktop packaging also needs these dependencies for the embedded mobile web client.

Add a project, select an installed and authenticated agent, and [start a session](site/content/docs/first-session.mdx). For device builds, see [mobile development](../mobile/README.md).

### Profiles and ports

Linked worktrees use separate profiles and ports. The main checkout uses `karas-dev`. Read `KARAS_DEV_INSTANCE` in the startup log or `out/dev-instance.json` for the profile directory, renderer port, and CDP port. Back up any state you need before removing a worktree. A later launch can clean up unused worktree profiles.

| Goal                                       | Command or environment variable                      |
| ------------------------------------------ | ---------------------------------------------------- |
| Use the shared profile                     | `pnpm dev --shared-profile`                          |
| Isolate the main checkout                  | `pnpm dev --worktree-profile`                        |
| Set a profile directory                    | `KARAS_DEV_USER_DATA_PATH`                           |
| Pin the renderer or CDP port               | `KARAS_DEV_RENDERER_PORT` or `REMOTE_DEBUGGING_PORT` |
| Seed an empty profile from an existing one | `pnpm dev --seed-profile=<directory>`                |
| Start with temporary data                  | `pnpm dev:fresh`                                     |

Seed only from a profile you trust. Projects, settings, and SSH targets can contain private information. Development builds may need fresh credentials for secrets encrypted by an installed app.

### Check a change

Run `pnpm tc:web` for renderer code and `pnpm tc:node` for main process code. Target the tests you changed with `pnpm test <file> --maxWorkers=2`. See [contributing](../.github/CONTRIBUTING.md) for the pre-push checks.

If a native module reports an ABI mismatch, run `pnpm run ensure:electron-runtime` before launching the desktop. Use `KARAS_DEV_MAIN_SOURCEMAPS=1` for main process source maps or `KARAS_DEV_BUNDLED=0` to diagnose renderer bundling. Before a dual-architecture macOS build, run `pnpm install:release`.

## Self-signed releases

Open **Actions → Self-signed release → Run workflow**. Select macOS, Android, or both. Leave **Create a GitHub Release** off to inspect the workflow artifacts without publishing a release. Anyone with access to the run can download its artifacts. A `v*` tag push builds both platforms and publishes automatically. Only run signing jobs on trusted commits. Restrict who can push release tags.

The version defaults to the root package version for manual runs. Enter `1.5.0` or `v1.5.0` to override it. A tag supplies the version on push. A suffix such as `-rc.1` marks the release as a prerelease. You can also check **Mark as a prerelease**. The workflow sets the desktop version and Android version name in the build checkout. Increase `expo.android.versionCode` in [`mobile/app.json`](../mobile/app.json) before distributing Android updates. An existing release cannot be overwritten by rerunning the job.

| Platform               | Files                                            |
| ---------------------- | ------------------------------------------------ |
| macOS on Apple silicon | `karas-macos-arm64.dmg`, `karas-macos-arm64.zip` |
| Android arm64          | `karas-android-arm64.apk`                        |

Each job includes `SHA256SUMS.txt`. Publication verifies each bundle and combines the checksums. In a directory containing all the release assets, run `shasum -a 256 -c SHA256SUMS.txt`. For a single file, run `shasum -a 256 <file>` and compare its line. Follow the [installation guide](site/content/docs/install.mdx) for the first macOS launch. Apple has not notarized these builds.

### Choose signing keys

With no secrets for a platform, each run creates and discards a new key. Configure persistent keys **before** distributing builds to regular users. Incomplete credentials fail the job.

- macOS ties Keychain access to the app's designated requirement. Reusing the certificate and bundle ID helps preserve access across updates. A new certificate can cause new prompts.
- Android requires a matching signing key and package ID for in-place updates. Switching keys can require an uninstall, which removes local data and pairing. Back up the keystore and passwords separately.

Use a private directory outside the checkout. Never commit keys, paste encoded archives in logs, or upload them as workflow artifacts. Base64 is reversible. The following Bash examples use an authenticated `gh` CLI. Set `REPO` to the current repository slug until the rename. You can also enter the same names in **Settings → Secrets and variables → Actions → Repository secrets**.

```bash
umask 077
mkdir -p "$HOME/.karas-signing"
cd "$HOME/.karas-signing"
REPO=Rinai-R/karas
```

### Generate a macOS identity and export a P12

Run this once with OpenSSL 3. Use an empty directory to avoid replacing an existing key. If you already have a self-signed code signing identity, export its certificate and private key together as a password-protected `.p12` from Keychain Access and skip generation.

```bash
export PATH="$(brew --prefix openssl@3)/bin:$PATH"
openssl req -new -newkey rsa:3072 -x509 -sha256 -days 3650 \
  -subj '/CN=Karas Code Signing' -keyout signing.key -out signing.pem \
  -addext 'basicConstraints=critical,CA:FALSE' \
  -addext 'keyUsage=critical,digitalSignature' \
  -addext 'extendedKeyUsage=critical,codeSigning'
openssl pkcs12 -export -inkey signing.key -in signing.pem -out signing.p12 \
  -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1
```

The export password protects the P12. Enter that password at the second command below. `MAC_SELF_SIGNED_IDENTITY` is optional. If set, use the certificate's exact common name.

```bash
base64 < signing.p12 | tr -d '\n' | gh secret set MAC_SELF_SIGNED_P12_BASE64 -R "$REPO"
gh secret set MAC_SELF_SIGNED_P12_PASSWORD -R "$REPO"
gh secret set MAC_SELF_SIGNED_IDENTITY -R "$REPO" --body 'Karas Code Signing'
```

The hosted runner imports the identity into a temporary keychain, grants trust for code signing, and removes trust and the keychain on exit. For local builds, import your own P12 into Keychain Access and trust it for code signing only. Check `security find-identity -v -p codesigning`. From the repository root on Apple silicon, run

```bash
export CSC_NAME='Karas Code Signing'
KARAS_CLI_BUILD_COMPILER=tsrs pnpm run build:release
pnpm run ensure:electron-runtime
pnpm exec electron-builder --config config/electron-builder.config.cjs \
  --mac dmg zip --arm64 --publish never -c.mac.notarize=false -c.forceCodeSigning=true \
  '-c.artifactName=karas-macos-${arch}.${ext}'
codesign --verify --deep --strict dist/mac-arm64/Karas.app
codesign -d -r- dist/mac-arm64/Karas.app
```

`build:release` builds the native helpers, CLI, and desktop, checks the bundled skills, and generates the renderer web manifest and mobile web client. Keep `out/` intact until electron-builder finishes. Its packaging hooks verify the copied runtime and unpack files that need real paths alongside `app.asar`.

For Developer ID distribution, replace the self-signed archive with a Developer ID Application certificate and private key. Use the existing `pnpm build:mac:release` path with `CSC_LINK`, `CSC_KEY_PASSWORD`, `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, and `APPLE_TEAM_ID`. Check the team ID in [`config/electron-builder.config.cjs`](../config/electron-builder.config.cjs) against your Apple team. This path enables hardened runtime and notarization. Remove the self-signed wrapper and `notarize=false` override when switching CI.

### Generate an Android keystore

Use JDK 17. Save the store password and the key password from the prompts. Upload the same archive and alias for every release.

```bash
keytool -genkeypair -storetype JKS -keystore karas.jks -alias karas \
  -keyalg RSA -keysize 3072 -validity 10000 -dname 'CN=Karas Android'
base64 < karas.jks | tr -d '\n' | gh secret set KARAS_ANDROID_KEYSTORE_BASE64 -R "$REPO"
gh secret set KARAS_ANDROID_KEYSTORE_PASSWORD -R "$REPO"
gh secret set KARAS_ANDROID_KEY_ALIAS -R "$REPO" --body karas
gh secret set KARAS_ANDROID_KEY_PASSWORD -R "$REPO"
```

For a local build, set `ANDROID_HOME` to your Android SDK and put `sdkmanager` on `PATH`. Export those four variables in your shell to reuse your signing key. With none set, the script generates a temporary keystore. Run from the repository root after installing both dependency sets.

```bash
sdkmanager 'platform-tools' 'platforms;android-37.0' 'build-tools;37.0.0' 'ndk;27.1.12297006' 'cmake;3.22.1'
pnpm -C mobile exec expo prebuild --platform android --no-install
bash mobile/scripts/build-release-apk.sh
```

The script supplies `KARAS_ANDROID_KEYSTORE_PATH` and requires release signing in the generated Gradle project. It checks the signer and native libraries before copying the APK to `artifacts/`. To check a key without building the app, run `bash mobile/scripts/build-release-apk.sh --check-signing-key`.
