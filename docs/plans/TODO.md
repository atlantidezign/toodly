# toodly — open work

The only planning file. Anything lasting about shipped work lives in the permanent docs ([FEATURES](../FEATURES.md), [USER_GUIDE](../USER_GUIDE.md), [DEVELOPER](../DEVELOPER.md), [MANUAL_TESTS](../MANUAL_TESTS.md), [CHANGELOG](../../CHANGELOG.md), [BUILDING](../BUILDING.md)); the checklist is [ROADMAP](../ROADMAP.md). When an item ships, move what is true and lasting to those docs and **delete the item here**; delete this file when it is empty. Order = priority (decided 2026-11-28).

## 0. Try everything on a real phone (the author does this)
Nothing below the emulator has been run on all devices. Check: Wi-Fi sync with the PC, camera scan of the pairing QR, back button, keyboard resizing, bottom bar vs system buttons (fixed natively, re-check), safe areas, Android 8–9 WebView, dark theme; the vault on the phone (secure screen, 30 s background lock, TOTP camera); two phones with one PC; the vault overwritten-version list; the clock moved back. Windows firewall prompt the first time the PC listens. iOS has never been built (needs a Mac; same code, expect small fixes — BUILDING.md). Bugs found here come before new features.

## 1. Phone features
- **Native scheduled reminders on Android.** Today the reminder engine runs in the WebView and only while the app is open. Plan: schedule the next days' reminders with the notification plugin at start and after each sync, reschedule on change; Android 12+ exact-alarm permission.
- **Gantt and Budget on the phone** (only these two views; decided). Keep a "mobile: shown / hidden" decision per view.
- **mDNS discovery** (`_toodly._tcp`) so the phone finds the PC when its address changes (today: pair again or edit the address). Android needs a multicast lock; iOS the local-network permission.

## 2. Release
- An APK job in `.github/workflows/release.yml` (needs the signing keystore as repository secrets).

## 3. Vault (in order)
1. **Password check, what is left**: flag passwords not changed for a long time (reused, weak and predictable ones shipped).
2. **Common-password check** on the master password (embedded list of the most common ones; a warning like the length check) and **passphrase generator** (embedded IT and EN word lists).
3. **Vault copy inside the zip backup** (optional, still encrypted). Restoring into an existing vault needs merge rules: reuse the sync rules.
4. **iOS counterparts** of the secure screen and backup exclusion (with the first iOS build).
5. **Biometric unlock on Android**: a hardware-backed Keystore key usable only after fingerprint/face wraps a **device-local** copy of the unlock secret; needs Kotlin and a small plugin so the secret never passes through the WebView. Rules for any quick unlock: device-local only, never synced or in a backup, tied to `meta_version` so it is invalidated when the password changes or the key rotates, can be switched off and wiped in Settings, the master password always remains possible. Do after the real-phone tests.
6. **Key rotation** (new vault key, re-encrypt every row, `meta_version`++; other devices must unlock again), with the `kdf`-parameter upgrade path and a change of Argon2 parameters.

## Later (noted, not now)
- Zip import/export from the phone (file picker / share sheet; the dialog plugin's save dialog on mobile is unverified).
- Attachments sync on demand (by id + size/hash; a remote delete of a task must still clean the PC's attachment files). The phone does not receive them today.

## Known limits to remember
- A phone relaying between two *servers* (two PCs) would push back rows it just received (the late-row fix assumes one PC server; DEVELOPER §10).

## Not planned
Autofill into other apps; "remember on this PC" quick unlock; per-field merge (of tasks or vault entries); a "Wi-Fi only on trusted networks" guard; propagating the deletion of a whole data set; a backup under a separate passphrase.
