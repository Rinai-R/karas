# Karas for phones

Works with the sessions, bots and topics of a computer that runs Karas. Pair it in Settings > Phones on the computer.

- `src/link`: the encrypted connection to a computer, directly or through a DSH relay, and pairing
- `src/desk`: paired computers and what they tell, as made in `karas-core`'s `remote/desk.rs`
- `src/screens` and `src/ui`: the pages, and what they are built from
- `modules/karas-stay`: keeps the app connected in the background on Android, and shows notifications
- `modules/karas-ports`: ports of the phone's own 127.0.0.1, at which pages of the computer are opened
- `modules/karas-updates`: downloads a new version of the app on Android, checks it and opens the installer
- `patches`: `react-native-webview` gave a page the camera without asking, as the app may use it

Notifications don't come from a push service: the phone stays connected and makes them itself. An iPhone doesn't let an app do that, so there are none on it.

`android` and `ios` are made by Expo from `app.json` and aren't in the repository.

```bash
bun install
bun run android   # builds and installs a development app, needs JDK 21 and the Android SDK
bun run ios       # needs Xcode
bun run typecheck && bun run test
```

## Releases

A tag such as `v0.3.2` releases the Android app together with the Mac app. The version in `app.json` has to be the same. It is signed with the key in the repository's secrets: `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD` and `ANDROID_CERTIFICATE_SHA256`. Android only installs an update that is signed with the same key, so it must not get lost.

The Android app looks for the latest release by itself and updates to it from Settings > About Karas. For that the release needs `Karas-Android.apk` with a `digest`, which GitHub adds.

The iPhone app is only built for the simulator. Installing it on a phone takes an Apple developer account.
