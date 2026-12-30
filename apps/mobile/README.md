# Velvet (Android, iOS)

Flutter app for Velvet. Android is the released one; iOS is a beta. Data is stored locally and can sync with a Velvet server.

## Sync

The app starts on a Welcome screen: **Create account**, **Sign in**, **Set up
with a code**, or **Use on this device only**. A setup code comes from
Settings → Account and devices → Set up another device on a signed-in device
(or `velvet pair`); paste it, or scan its QR code. Settings → Account and devices
also has the devices list, tokens, password change and the encryption key.
To use another server, sign out and sign in there. If a server has moved and
redirects, the app follows it by itself.

## Testing

From `apps/mobile`:

```
flutter analyze
flutter test --exclude-tags golden   # what CI runs
flutter test --tags golden           # golden screenshots (Windows only)
flutter test --update-goldens --tags golden   # regenerate after a UI change
```

The goldens in `test/goldens` are 412x915 dp phone screens at 2.625x, light and
dark, at a fixed clock (Fri 2026-12-04 10:00) over a scripted engine. They load
Roboto and the Material icon font from the Flutter SDK, so they need a local
Flutter install. They are generated on Windows and not comparable with Linux
rendering, so CI excludes the `golden` tag. Review the changed PNGs in the diff
after regenerating.

## Release build

From `apps/mobile`:

```
flutter build apk --release --split-per-abi --dart-define=VELVET_COMMIT=$(git rev-parse HEAD)
```

`VELVET_COMMIT` is the commit shown as "Build" in Settings → About (shortened to
7 characters; `dev` when left out, as in local debug builds). CI passes
`${{ github.sha }}`.

APKs land in `build/app/outputs/flutter-apk/` (`app-arm64-v8a-release.apk` for
most phones, `app-x86_64-release.apk` for the emulator).

### Signing

Create a keystore once (keep the passwords in a password manager):

```
keytool -genkeypair -v -keystore %USERPROFILE%\.prio\release.jks -alias prio -keyalg RSA -keysize 4096 -validity 10000
```

Then create `android/key.properties` (git-ignored; so is `*.jks`). On Windows
double the backslashes (or use forward slashes):

```
storeFile=C:\\Users\\<you>\\.prio\\release.jks
storePassword=...
keyAlias=prio
keyPassword=...
```

Use an absolute `storeFile` path; a relative path is relative to `android/`.
If `key.properties` exists, the release build is signed with it and fails if a
field is missing or the keystore file is not found. If it does not exist, the
release APK is signed with the debug key (Gradle prints a warning), so CI
builds still work. Do not distribute debug-signed APKs.

### Install

```
adb install -r build/app/outputs/flutter-apk/app-arm64-v8a-release.apk
```

### Each release

1. Bump `version` in `pubspec.yaml` (for example `0.3.0+1` to `0.3.1+2`; the
   number after `+` is the Android versionCode and must increase). Merge it.
2. Check the release build on a real phone first, because the resource shrinker
   only runs in release builds: on `main`, `flutter build apk --release
   --split-per-abi`, install `app-arm64-v8a-release.apk`, and check that a
   timed reminder fires and Mark completed works.
3. Tag `main` and push the tag (`git tag -s vX.Y.Z -m vX.Y.Z && git push origin
   vX.Y.Z`). CI then:
   - publishes the web image `ghcr.io/porplehq/velvet-web:X.Y.Z`;
   - builds the signed APKs and attaches them to the tag's GitHub release as
     `velvet-X.Y.Z-<abi>.apk` (job `android-release`). It fails if the tag
     doesn't match `version` in `pubspec.yaml`.

   Phones install from the release page, or track it with Obtainium.

### Signing secrets for CI

The `android-release` job signs with the same keystore as local builds. It
reads four repository secrets (Settings → Secrets and variables → Actions) and
fails without them rather than publish debug-signed APKs:

| Secret | Value |
|---|---|
| `ANDROID_KEYSTORE_BASE64` | the keystore file, base64 (`base64 -w0 release.jks`, or `[Convert]::ToBase64String([IO.File]::ReadAllBytes("release.jks"))` in PowerShell) |
| `ANDROID_KEYSTORE_PASSWORD` | `storePassword` from `key.properties` |
| `ANDROID_KEY_ALIAS` | `keyAlias` |
| `ANDROID_KEY_PASSWORD` | `keyPassword` |

With `gh`: `gh secret set ANDROID_KEY_ALIAS -R porplehq/velvet` prompts for the
value; `gh secret set ANDROID_KEYSTORE_BASE64 -R porplehq/velvet < release.jks.b64`
reads it from a file.

### Back up the keystore

Store `release.jks` and its passwords in a password manager. If you lose it,
updates signed with a new key cannot install over the existing app. You would
have to uninstall first, which deletes local data. Synced data comes back by
joining again.

## iOS

There is no Mac needed: CI builds it, when started by hand.

- `gh workflow run ci.yml -f run=ios --ref <branch>`: the integration tests on a
  simulator (`tool/ci_ios.sh`), pictures of the main screens (artifact
  `ios-screens`) and an unsigned release build.
- `gh workflow run ci.yml -f run=testflight`: a signed build, uploaded to App
  Store Connect for TestFlight. The version comes from `pubspec.yaml`, the build
  number is the CI run's.

`run=testflight` needs four repository secrets and fails without them:

| Secret | Value |
|---|---|
| `APPLE_TEAM_ID` | the team ID of the developer account |
| `APPSTORE_ISSUER_ID` | the issuer ID, above the list of team keys in App Store Connect |
| `APPSTORE_KEY_ID` | the ID of a team key with the Admin role, which Xcode needs to sign |
| `APPSTORE_PRIVATE_KEY` | the text of its `.p8` file |

What differs from Android: no widgets, instant sync or wallpaper colors; the
background sync runs when iOS likes; "Keep reminding" reminds once more, then
again after the app was opened.

## Dev tooling

- `tool/e2e.sh`: end-to-end run against a local server and the emulator
  (for example `bash tool/e2e.sh smoke`).
- `tool/codegen.sh`: regenerates generated code.
