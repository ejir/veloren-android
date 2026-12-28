# Veloren Android (arm64, NativeActivity)

This is an experimental Android packaging path for the Voxygen client. It builds a
standalone, landscape APK for 64-bit ARM devices. The Gradle project is a thin
wrapper around the repository's Rust workspace; it does not replace the desktop
build.

## Build requirements

- JDK 17
- Android SDK Platform 35, Android build tools, CMake 3.22.1, and NDK
  `28.0.13004108`
- The nightly Rust toolchain pinned by `../rust-toolchain`
- Rust target `aarch64-linux-android`
- Gradle 8.11.1 and `cargo-ndk`
- Git LFS assets fetched into the checkout

Install the Rust pieces with:

```sh
rustup target add aarch64-linux-android
cargo install cargo-ndk
```

Set `ANDROID_HOME` (or `ANDROID_SDK_ROOT`) to the SDK directory. Then build and
install a debug APK with:

```sh
cd android
gradle :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

The Rust library is cross-compiled by `cargo ndk` during Gradle's `preBuild`.
The generated APK is arm64-only; x86 emulators and 32-bit devices are not
included in this first target.

## CI release pipeline

Pushing a semantic-version tag such as `android-v0.18.0` runs
`../.github/workflows/android-release.yml`. The workflow builds, verifies, and
attaches a signed arm64 APK and SHA-256 checksum to a GitHub Release. Android's
version name comes from the tag; its version code is derived from the major,
minor, and patch numbers.

Before the first release, create and securely back up a dedicated Android
keystore outside the repository. Add these repository Actions secrets:

- `ANDROID_RELEASE_KEYSTORE_BASE64` — base64-encoded `.jks` file
- `ANDROID_RELEASE_KEYSTORE_PASSWORD`
- `ANDROID_RELEASE_KEY_ALIAS`
- `ANDROID_RELEASE_KEY_PASSWORD`

For example, generate a JKS key and encode it on Linux with:

```sh
keytool -genkeypair -storetype JKS -keystore veloren-release.jks -alias veloren
base64 -w0 veloren-release.jks
```

Never commit the keystore or its passwords. Every Android update must be signed with the same
keystore; loss of the key prevents updating installs made with prior releases.

## Assets and storage

The Gradle task stages the repository `assets/` tree into the APK and creates an
asset index and SHA-256 version marker. On first launch (and after an asset
update), NativeActivity copies those assets into its private app data directory
before Voxygen initializes its asset cache. This costs roughly 450 MB of
additional device storage on top of the APK. The assets stay private to the app;
no broad or external-storage permission is requested.

For Play Store distribution, the large asset payload must move to Play Asset
Delivery or another on-demand asset mechanism rather than remain in the base
APK. The CI release is a signed, arm64 sideload APK for device testing and
direct distribution; it is not Play Store-ready.

## Singleplayer (offline)

The `android` Cargo feature now includes `singleplayer`, so both the Gradle debug
build and the CI release build ship with the embedded server enabled. No account,
auth server, network connection, or external game server is required.

- **Entry:** On the title screen tap **Singleplayer**, then **Play**. On first use
  the selector automatically creates and selects a world using the bundled
  pre-generated world map, so starting a game copies the map rather than running
  full procedural world generation on the phone.
- **World management:** Use **New World**, world name/seed fields, **Create Custom**,
  and the map sliders to create or customize worlds. World name and seed fields
  summon the Android soft keyboard when focused. Custom map generation settings
  are scrollable; **Play** and world management buttons stay pinned at the bottom.
  Large custom maps (high `x_lg`/`y_lg` or erosion quality) can take a long time
  and significant RAM on mobile devices.
- **Offline transport:** Singleplayer connects over Veloren's in-process MPSC
  channel; singleplayer startup does not bind external TCP game or query sockets.
  `INTERNET` permission in the manifest is only needed for optional multiplayer.
- **Saving:** Character data (inventory, skills, position, pets, etc.) is stored
  in each world's SQLite database and simulation state is saved in the world's
  private directory under `userdata/singleplayer_worlds/`. Leaving a session via
  the in-game menu (or closing the app through the normal lifecycle) disconnects
  with persistence and waits for the database/rtsim writes before the server
  thread exits.
- **Backgrounding:** Switching apps or turning off the screen pauses the
  singleplayer simulation and mutes audio; returning restores sound and unpauses
  only if the game was not already manually paused. Manual pause/settings/logout
  remain in the escape menu, opened with the top-left touch **Menu** button.
  Android can still kill a process that stays backgrounded for a long time, so
  use **Save and quit** in the menu before leaving a session for an extended
  period.

## Controls

Menus use the existing touch-aware UI. In a game session, the lower-left area is
a virtual movement stick; swipe on the right side to turn the camera. The
translucent right-side targets are attack, secondary action, jump, interact,
and roll. The top-left menu buttons open Inventory, Diary, and the Escape menu
(which pauses singleplayer and contains settings and logout).
Hardware keyboard and gamepad input remain available where Android exposes them.

## Current scope

This is an early porting path, not a release-ready Android client. It targets
arm64 Vulkan/OpenGL-capable devices. Offline singleplayer is bundled, and online
multiplayer uses the same server addresses/authentication options as desktop.
Graphics quality defaults to low on Android. Building the APK in CI or a
workstation environment does not by itself verify rendering or touch behavior
on physical hardware; test on a real device before distribution.
