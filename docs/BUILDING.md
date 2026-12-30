# Building toodly

## Requirements

- Node.js 20.19+ or 22.12+ (not 21.x: Vite 8 needs them) and npm
- Rust stable (<https://rustup.rs>)
- Windows: Microsoft C++ Build Tools + WebView2 (already present on up-to-date Windows 10/11)
- macOS: Xcode Command Line Tools
- Linux: `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev`

## Development

```bash
npm install
npm run tauri dev      # development with hot reload
```

Other scripts: `npm run check` (svelte-check), `npm run build` (**frontend only** → `build/` folder: it is not the app, Tauri uses it as web content).

## Windows shortcuts

Five files in the project root, to double-click or run from a terminal:

| File | What it does |
|---|---|
| `run.cmd` | `npm run tauri dev` |
| `run-android.cmd` | `npm run android:setup`, then `npm run tauri android dev` on the phone connected by USB or the running emulator (`run-android.cmd "<device name>"` when there are several) |
| `build.cmd` | `npm run tauri build`, then opens `src-tauri\target\release\bundle`. With a signing key it also prepares the update files in `release\v<version>` ([UPDATES.md](UPDATES.md)) |
| `keygen.cmd` | Once: creates the key that signs the updates |
| `apk.cmd` | `npm run android:setup`, release APK for 64-bit ARM phones, signed with the debug key and copied to the Desktop as `toodly.apk`. The signing step is `scripts/apk-desktop.ps1` |

## Creating the executable / installer

`npm run tauri build` builds the frontend (`npm run build`), then the Rust backend in release mode, and finally packages the installers **for the operating system you run it on** (Tauri does not cross-compile: to get Windows, macOS and Linux builds you need to build on each one, or use the CI below). The result is not in `build/` but in `src-tauri/target/release/`:

| System | Direct executable | Installers / packages (`src-tauri/target/release/bundle/…`) |
|---|---|---|
| **Windows** | `src-tauri/target/release/toodly.exe` (requires WebView2) | `nsis/toodly_1.7.0_x64-setup.exe`, `msi/toodly_1.7.0_x64_en-US.msi` |
| **macOS** | — | `macos/toodly.app`, `dmg/toodly_1.7.0_<arch>.dmg` |
| **Linux** | `src-tauri/target/release/toodly` | `deb/*.deb`, `rpm/*.rpm`, `appimage/*.AppImage` |

Useful commands:

```bash
npm run tauri build                          # all formats of the current system
npm run tauri build -- --bundles nsis        # Windows: only the .exe installer (no MSI/WiX)
npm run tauri build -- --bundles msi         # Windows: only the MSI
npm run tauri build -- --bundles deb,appimage   # Linux
npm run tauri build -- --bundles dmg         # macOS
npm run tauri build -- --target universal-apple-darwin   # macOS Intel + Apple Silicon
npm run tauri build -- --no-bundle           # only the executable, no installer
```

First build: it needs the prerequisites above and a few minutes to compile the Rust dependencies. The MSI bundle downloads WiX by itself on first use (Windows). Packages are not signed: Windows SmartScreen and macOS Gatekeeper will show a warning until code signing is configured.

## Android (experimental)

The Android app is the same project built for the `android` target (see [DEVELOPER.md §10](DEVELOPER.md) and [plans/TODO.md](plans/TODO.md)). Minimum Android is 8.0 (API 26); any installed platform (e.g. API 35) works for building. **The first builds are likely to need small fixes.**

### One-time setup on Windows (PowerShell)

1. **Android Studio** with, in *SDK Manager → SDK Tools*: *Android SDK Platform-Tools*, *Android SDK Build-Tools*, *NDK (Side by side)* and *Android SDK Command-line Tools*. It brings its own JDK (the `jbr` folder).
2. **Check what is already set**, then set what is missing (replace `<version>` with the folder name shown by the last `dir`):
   ```powershell
   echo $env:JAVA_HOME
   echo $env:ANDROID_HOME
   echo $env:NDK_HOME
   dir "$env:LOCALAPPDATA\Android\Sdk\ndk"

   setx JAVA_HOME "C:\Program Files\Android\Android Studio\jbr"
   setx ANDROID_HOME "$env:LOCALAPPDATA\Android\Sdk"
   setx NDK_HOME "$env:LOCALAPPDATA\Android\Sdk\ndk\<version>"
   ```
   `JAVA_HOME` must point to the folder that contains `bin\java.exe` (adjust it if Android Studio is installed elsewhere). **Close and reopen the terminal (and the editor)** after `setx`.
3. **Rust targets**:
   ```powershell
   rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
   rustup target list --installed
   ```
4. **Windows Developer Mode** (Settings → For developers): Tauri creates symbolic links.
5. **Accept the Android licences**:
   ```powershell
   & "$env:ANDROID_HOME\cmdline-tools\latest\bin\sdkmanager.bat" --licenses
   ```
6. In the project: `npm run tauri android init` (creates `src-tauri/gen/android/`; run it once, and again only after changing the identifier or plugins).

### Run and build

```powershell
npm run tauri android dev                      # on the connected phone or the running emulator
npm run tauri android dev -- "<device name>"   # when several devices are available
npm run tauri android build -- --apk           # release APK (debug-signed unless a keystore is configured)
```
The first run compiles the Rust code for Android and takes several minutes.

- **Real phone**: enable *Developer options → USB debugging*, connect by USB and accept the prompt on the phone.
- **Emulator**: Android Studio → *Device Manager → Create Device*, system image **x86_64** (API 35 is fine), start it **before** the command. It needs hardware virtualisation (Hyper-V / Windows Hypervisor Platform).
- **Dev server**: `tauri android dev` sets `TAURI_DEV_HOST` to the PC's network address and `vite.config.ts` makes Vite listen there. If the command stays on *Waiting for your frontend dev server to start on http://…:1420* check that nothing else uses port 1420 and that the Windows firewall lets it in (PowerShell as administrator):
  ```powershell
  New-NetFirewallRule -DisplayName "toodly dev" -Direction Inbound -Protocol TCP -LocalPort 1420,1421 -Action Allow -Profile Private,Public
  ```
- **"Creation symbolic link is not allowed for this system"** at the end of the build: Windows Developer Mode is off or not yet applied. Turn it on (Settings → For developers), **close every terminal and the editor, reopen**, and retry; if it persists, run the terminal once as administrator (or add your user to the *Create symbolic links* policy in `secpol.msc`).
- To try the phone layout without Android, open the app (or `npm run dev` in a browser) with `?mobile=1`, or set `localStorage['toodly.forceMobile']='1'`.

### Quick APK for your own phone (no USB, no keystore)

A **debug** APK is signed automatically with the debug key, so it installs without creating a keystore. On Windows `apk.cmd` gives a smaller release APK that installs the same way; see also *Debug or release on the phone?* below.

```powershell
npm run android:setup                                          # once, after every `android init`
npm run tauri android build -- --apk --debug --target=aarch64  # 64-bit ARM phones (almost all)
```
The file is `src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk` (with `--target=aarch64` the folder may be `arm64` instead of `universal`; search for `*.apk` under `outputs`). Move it to the phone without a cable: e-mail or a cloud drive (Drive, OneDrive), a messenger "saved messages" chat, or a USB-less share such as Quick Share / Nearby Share. On the phone open the file; Android asks once to allow installing from that app (*Install unknown apps*) — accept. To update, build and install again: same debug key, so data is kept. If Android says the app conflicts with an existing one, uninstall the old one first (this deletes its data).

**"App non installata" / "App not installed"** almost always means the APK is **not signed** (a plain `--apk` release build, without `--debug` and without a keystore, is unsigned). Either rebuild with `--debug`, or sign the file you already have with the debug key (PowerShell, from the project folder):

```powershell
$bt = (Get-ChildItem "$env:ANDROID_HOME\build-tools" | Sort-Object Name | Select-Object -Last 1).FullName
$apk = Get-ChildItem src-tauri\gen\android\app\build\outputs\apk -Recurse -Filter "*unsigned*.apk" | Select-Object -First 1
& "$bt\zipalign.exe" -f -p 4 $apk.FullName "$env:TEMP\toodly-aligned.apk"
& "$bt\apksigner.bat" sign --ks "$env:USERPROFILE\.android\debug.keystore" --ks-pass pass:android --key-pass pass:android --out "$env:USERPROFILE\Desktop\toodly.apk" "$env:TEMP\toodly-aligned.apk"
```

This was verified on a real phone: the unsigned release APK was refused, the same file signed with the debug key as above installed. Write the option as `--target=aarch64` (with the `=`): `--target aarch64` failed in PowerShell through `npm run`.

Other causes: an older toodly signed with a different key is installed (uninstall it first), a 32-bit phone with an `aarch64`-only APK (use `--target=armv7` or the universal APK), no free space. Compiling all four architectures in release is slow: use `--target=aarch64` while testing.

### Debug or release on the phone?

**Use the release APK** (`apk.cmd`) to try the app and for everyday use: it is much smaller, faster, and it is the version people really get. **Use a debug build only to understand a problem that happens on the phone**:

- its WebView can be inspected: connect the phone by USB, open `chrome://inspect` in Chrome on the PC and choose toodly to see console errors, elements, styles and network. A release build does not allow it;
- errors from the Rust side are easier to read.

For that, `run-android.cmd` (`npm run tauri android dev`) is handier than a debug APK: it installs the debug version and updates the interface while the code changes.

A debug build can also **hide bugs**: only release builds go through R8, which removes code it believes unused (the crash when opening the camera happened only in release, see the R8 rules in *Android customisations* below). Always try the release APK before publishing.

### Release APK (to install or distribute)

```powershell
npm run tauri android build -- --apk                     # universal APK (all architectures)
npm run tauri android build -- --apk --target=aarch64    # smaller: only 64-bit ARM phones (most devices)
npm run tauri android build -- --aab                     # Android App Bundle, the format Google Play wants
```
The files end up under `src-tauri/gen/android/app/build/outputs/` (`apk/universal/release/…` and `bundle/universalRelease/…`). **An unsigned release APK cannot be installed**: sign it first (or use the debug build above).

1. Create a keystore **once** and keep it (and its passwords) safe and **out of git** — losing it means you can no longer publish updates of the same app:
   ```powershell
   keytool -genkey -v -keystore "$env:USERPROFILE\toodly-release.jks" -keyalg RSA -keysize 2048 -validity 10000 -alias toodly
   ```
2. Create `src-tauri/gen/android/keystore.properties` (git-ignored) with `password=…`, `keyAlias=toodly` and `storeFile=C:/Users/<you>/toodly-release.jks`.
3. In `src-tauri/gen/android/app/build.gradle.kts` read that file and use it for the release build (snippet from the Tauri documentation, *Distribute → Sign → Android*; check it against the current docs):
   ```kotlin
   import java.io.FileInputStream
   // …
   val keystoreProperties = java.util.Properties().apply { load(FileInputStream(rootProject.file("keystore.properties"))) }
   android {
       signingConfigs {
           create("release") {
               keyAlias = keystoreProperties["keyAlias"] as String
               keyPassword = keystoreProperties["password"] as String
               storeFile = file(keystoreProperties["storeFile"] as String)
               storePassword = keystoreProperties["password"] as String
           }
       }
       buildTypes { getByName("release") { signingConfig = signingConfigs.getByName("release") } }
   }
   ```
4. Build again and install: `adb install src-tauri\gen\android\app\build\outputs\apk\universal\release\app-universal-release.apk` (or copy the file to the phone; Android asks to allow installing from that source).

`src-tauri/gen/android/` is generated by `android init` but meant to be committed (it contains your Gradle edits); its own `.gitignore` already excludes `local.properties` and build output. Never commit `keystore.properties` or the `.jks`. Version number: the APK takes `version` from `tauri.conf.json`; Google Play also needs an increasing `versionCode` (derived from it, or set `bundle.android.versionCode`).

### Sync from the emulator
The emulator sits on a virtual network and cannot see the PC at its Wi-Fi address: the PC is **`10.0.2.2`** from inside the emulator. Before *Pair a device…* on the PC, type `10.0.2.2` in the *PC address* field. A real phone on the same Wi-Fi needs nothing. The first time the PC listens, the Windows firewall asks to allow `toodly` on private networks.

## iOS (experimental, needs a Mac)

The same mobile code runs on iOS (iPhone/iPad), so with a Mac you can build for it just as you build the macOS app. **Nothing of this has been tried**: it uses the same code as Android (`cfg(mobile)`) and the same sync, but iOS may need its own small fixes.

One-time setup (macOS):
1. Install **Xcode** from the App Store, open it once and accept the licence; install the command-line tools (`xcode-select --install`) and **CocoaPods** (`brew install cocoapods`).
2. Add the Rust targets: `rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios`.
3. In the project: `npm run tauri ios init` (creates `src-tauri/gen/apple/`; commit it like the Android one).

Run and build:
```bash
npm run tauri ios dev                  # asks for a simulator or a connected iPhone
npm run tauri ios build                # builds an .ipa (archive) for distribution
```
- The **simulator** needs nothing else. A **real iPhone** (and any distribution: TestFlight, App Store, ad hoc) needs an Apple developer account: put its Team ID in `src-tauri/tauri.conf.json` → `bundle.iOS.developmentTeam` (or the `APPLE_DEVELOPMENT_TEAM` environment variable). A free account can run on your own phone for 7 days at a time; distribution needs the paid programme.
- `src-tauri/tauri.ios.conf.json` gives iOS its identifier and single window; `src-tauri/Info.ios.plist` adds the **local network permission text**, without which iOS 14+ blocks the connection to the PC (the first sync shows a system prompt: allow it).
- Same dev-server rule as Android: on a real iPhone `tauri ios dev` serves the frontend through the PC's network address (see the `TAURI_DEV_HOST` note above). In the simulator the PC is reachable as `localhost`, so for sync type `localhost` (or the PC address) in *PC address*.
- Limits: no tray/shortcuts/multi-window (same as Android); the hardware back button does not exist; notifications use the iOS permission prompt.

## CI for all platforms

`.github/workflows/release.yml` builds Windows, macOS (universal) and Linux on GitHub Actions and attaches the installers as artifacts (manual start from *Actions → Build installer → Run workflow*, or by pushing a `v*` tag).

**Releasing**: move the *Unreleased* items of `CHANGELOG.md` under `## [x.y.z] - date`, bump the version (`package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`), commit, then `git tag vx.y.z && git push --tags`. For a tag the workflow verifies that the tag matches `package.json` and that the changelog has a section for it, runs `npm test`, builds the three platforms and publishes a GitHub release with the installers attached and that changelog section as its description.

## Releasing a new version

The version lives in three places and must be kept aligned: `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`. For a release the app can install by itself, sign the build and attach `latest.json`: [UPDATES.md](UPDATES.md).

## Project structure

See [DEVELOPER.md](DEVELOPER.md) for the repository layout, architecture and where data is stored.

## Camera (QR scan for sync pairing)

The phone reads the pairing QR with `tauri-plugin-barcode-scanner` (mobile-only dependency in `src-tauri/Cargo.toml`, permission `barcode-scanner:default` in `capabilities/mobile.json`). After pulling these changes run `npm install` once, then rebuild (`npm run tauri android dev`). Android asks for the camera permission at the first scan; iOS needs `NSCameraUsageDescription` (already in `src-tauri/Info.ios.plist`). The emulator has no real camera: paste the code there instead. If the Android build ever breaks because of the plugin, remove the `[target...]` dependency, the `#[cfg(mobile)]` block in `lib.rs`, the permission and the import in `SyncSettings.svelte`: pasting the code keeps working.

## Android customisations (icons, secure screen, no backup, R8 rules)

`src-tauri/gen/` is generated by `npm run tauri android init` and git-ignored, so our changes to it are re-applied by a script. **Run it after every `tauri android init`** (and once now):

```powershell
npm run android:setup
```

It (1) copies the launcher icons — the same purple check as the desktop icon, adaptive + legacy, kept in `src-tauri/icons/android/` — over the generated resources; (2) rewrites `MainActivity.kt` adding the `ToodlySecure` bridge the vault screen uses for `FLAG_SECURE` (no screenshots / recent-apps preview); (3) sets `android:allowBackup="false"` in the manifest so Google backup never uploads the encrypted vault; it also declares `ACCESS_LOCAL_NETWORK` and adds the `ToodlyLocalNet` bridge that asks for it (needed from Android 17, otherwise the connection to the PC just times out); it declares `USE_EXACT_ALARM` (`SCHEDULE_EXACT_ALARM` up to Android 12L) so reminders ring on time, and `CHANGE_WIFI_MULTICAST_STATE`, used by the multicast lock that lets the phone find the PC again by mDNS; (4) writes `app/proguard-toodly.pro`, which keeps the ML Kit classes the QR scanner creates by reflection (without it a **release** build closes as soon as the camera opens, while a debug build works). It is safe to run more than once. Then rebuild (`npm run tauri android dev`).

For iOS, on the Mac run `npm run tauri icon src-tauri/icons/icon.png` after `tauri ios init`; it fills the AppIcon set. The iOS equivalents of `FLAG_SECURE` and the backup exclusion are not done (untried).
