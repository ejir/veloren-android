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

Menus use the existing touch-aware UI. In a game session, the pointer is grabbed
and the translucent circular touch overlay is drawn on top of the HUD. Hardware
keyboard and gamepad input remain available where Android exposes them.

- **Movement stick (lower left):** Touch anywhere in the left stick zone
  (`x < 42%` width, `y > 30%` height, outside buttons) to anchor the stick ring
  under that finger. The thumb knob tracks your finger with a 12% travel deadzone
  and clamps to the ring; pushing up moves forward (analog magnitude). Releasing
  the finger centres movement back to zero. A second finger landing in the stick
  zone becomes camera look rather than stealing the stick.
- **Camera look:** Touch outside the stick zone and buttons and drag. Look delta
  is normalised by screen height (so sensitivity is consistent across
  resolutions), scaled by your pan sensitivity and the touch camera sensitivity
  slider, and single-event spikes are clamped to 12% of screen height to avoid
  camera flings. Y inversion follows your mouse Y inversion setting.
- **Right-hand combat cluster:** Attack (large circle at lower right), Secondary
  (alt/special), Jump, Roll, plus Interact when a target or dialogue is available.
  Buttons show a bright gold ring while a finger is pressing them, distinct from
  the green ring used for persistent toggle states (wielded, lantern on,
  blocking, sneaking, More expanded, etc.).
- **More and context actions:** The **More** button sits on the right side within
  thumb reach. Tapping it toggles a large-button context grid to the left of
  More; a page indicator button (e.g. `1/2`) appears beside More when there are
  multiple pages. Chat leads the grid, while the first three enabled non-chat
  context actions (such as Mount/Unmount, Trade, Stay/Follow) stay anchored in a
  fixed column that never moves when More opens, pages change, or context
  targets appear/disappear. Context actions include Wield/Sheathe, Block (when
  wielding), Lantern (when dark or lit), Glide, Sneak, Sit, Crawl, Dance, Greet,
  Zoom In/Out/Lock, etc., shown only when currently usable. On death, gameplay
  buttons hide and a central Respawn button appears alongside menu buttons and
  Chat/More.
- **Circular forgiving hit targets, never overlapping:** Buttons are circular
  with a 4% radius forgiveness margin, laid out in screen-height units with
  non-overlapping circles and hit regions across landscape aspect ratios from
  6:5 tablets to ultrawide phones, clear of the bottom hotbar and minimap. Size
  scale (`0.85x` to `1.15x`) is applied to the layout itself.
- **Top-left menus and hotbar slots:** Inventory, Diary, and Menu (Escape) stay
  at the top left, with quick slots `1`–`5` below them. Menu (Escape) opens the
  in-game menu (pauses offline singleplayer and provides Settings and Logout).
- **Anti-stuck input guarantees:** Multi-finger presses on the same action are
  ref-counted (lifting one finger while another still holds the button does not
  send release; More/NextPage act once per press edge). Held buttons whose
  region disappears (e.g. an Interact prompt vanishing) release automatically.
  Opening menus, ungrabbing the pointer, cancelling touches, backgrounding the
  app, or exiting releases all held inputs cleanly.

### Touch appearance and sensitivity settings

Three persistent sliders are available under **Gameplay Settings** (reset by
Reset Gameplay Settings, strings in English and Simplified Chinese):

- **Touch button opacity** (`0.25`–`0.90`, default `0.55`): Base alpha of rings,
  fills, knob, and labels.
- **Touch button size** (`0.85`–`1.15`, default `1.00`): Scales button diameters,
  stick travel, and grid layout together.
- **Touch camera sensitivity** (`0.4`–`2.5`, default `1.00`): Multiplier on the
  screen-height-normalised touch camera sensitivity.

## Troubleshooting

- **`Veloren assets are missing or Git LFS files have not been fetched`** —
  `stageVelorenAssets` checks `assets/common/canary.canary` before staging the
  asset tree. Fetch the LFS objects in the repository root with
  `git lfs install && git lfs pull`, then retry the Gradle build.
- **`NDK libc++_shared.so not found`** — the build copies the prebuilt C++
  runtime from `android.ndkDirectory`, which must be NDK `28.0.13004108`.
  Install the pinned version with
  `sdkmanager --install "ndk;28.0.13004108"` and make sure `ANDROID_HOME` (or
  `ANDROID_SDK_ROOT`) points to the SDK that contains it.
- **Release build fails the signing check** — `verifyReleaseSigning` requires
  `ANDROID_RELEASE_KEYSTORE_PATH`, `ANDROID_RELEASE_KEYSTORE_PASSWORD`,
  `ANDROID_RELEASE_KEY_ALIAS`, and `ANDROID_RELEASE_KEY_PASSWORD`, and checks
  that the keystore file exists. CI additionally decodes
  `ANDROID_RELEASE_KEYSTORE_BASE64` and validates the JKS alias and key
  password with `keytool` before building. Always reuse the same keystore for
  updates so existing installs can be upgraded.
- **`UnsatisfiedLinkError` on launch** — the APK ships `arm64-v8a` libraries
  only and requires `minSdk 26`; x86 emulators and 32-bit devices are not
  supported. Test on an arm64 device or emulator with Vulkan/OpenGL ES 3
  support.
- **Slow first launch or low storage** — NativeActivity extracts the bundled
  assets into private app storage once per asset version (~450 MB). Clear
  enough space before installing. Clearing the app's data repeats the
  extraction and also deletes local singleplayer worlds stored under
  `userdata/singleplayer_worlds/`, so use **Save and quit** before uninstalling.

## Current scope

This is an early porting path, not a release-ready Android client. It targets
arm64 Vulkan/OpenGL-capable devices. Offline singleplayer is bundled, and online
multiplayer uses the same server addresses/authentication options as desktop.
Graphics quality defaults to low on Android. Building the APK in CI or a
workstation environment does not by itself verify rendering or touch behavior
on physical hardware; test on a real device before distribution.
