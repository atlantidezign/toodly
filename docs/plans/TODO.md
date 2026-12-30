# toodly — open work

The only planning file. Anything lasting about shipped work lives in the permanent docs ([FEATURES](../FEATURES.md), [USER_GUIDE](../USER_GUIDE.md), [DEVELOPER](../DEVELOPER.md), [MANUAL_TESTS](../MANUAL_TESTS.md), [CHANGELOG](../../CHANGELOG.md), [BUILDING](../BUILDING.md)); the general direction is in [ROADMAP](../ROADMAP.md), known limitations in [DEVELOPER §12](../DEVELOPER.md). When an item ships, move what is true and lasting to those docs and **delete the item here**; delete this file when it is empty. Order = priority (decided 2026-11-28).

## 0. Try everything on real devices (the author does this)
- **Phone**: camera scan of the pairing QR, back button, keyboard resizing, bottom bar vs system buttons (fixed natively, re-check), safe areas, Android 8–9 WebView, dark theme; the vault on the phone (secure screen, 30 s background lock, TOTP camera); two phones with one PC; the vault overwritten-version list; the clock moved back. Windows firewall prompt the first time the PC listens. (Wi-Fi sync with the PC works on the author's phone.)
- **1.6.0, PC and phone**: Notes, news from sync, *Delete notes* / *Delete vault*; on Windows, a reminder with toodly only in the tray (tried on Linux). Steps in [MANUAL_TESTS](../MANUAL_TESTS.md).
- **Updating from the app on Windows**: from 1.6.1 to the next release (steps in [MANUAL_TESTS](../MANUAL_TESTS.md)).
- **iOS** has never been built (needs a Mac; same code, expect small fixes — BUILDING.md).

Bugs found here come before new features.

## 1. Phone features
- **Native scheduled reminders on Android.** Today the reminder engine runs in the WebView and only while the app is open. Plan: schedule the next days' reminders with the notification plugin at start and after each sync, reschedule on change; Android 12+ exact-alarm permission.
- **Gantt and Budget on the phone** (only these two views; decided). Keep a "mobile: shown / hidden" decision per view.
- **mDNS discovery** (`_toodly._tcp`) so the phone finds the PC when its address changes (today: pair again or edit the address). Android needs a multicast lock; iOS the local-network permission.

## 2. Release
- An APK job in `.github/workflows/release.yml` (needs the signing keystore as repository secrets).
- Add `npm run check` to the same workflow (`npm test` already runs there). Fix its one error first: `process` in `vite.config.ts` needs `@types/node`.
- Re-enable the `v*` tag trigger, switched off for now in the workflow.
- Sign the builds in the workflow and publish `latest.json` ([UPDATES](../UPDATES.md)), so that CI releases can be installed from the app.

## 3. Vault (in order)
1. **Password check, what is left**: flag passwords not changed for a long time (reused, weak and predictable ones shipped).
2. **Common-password check** on the master password (embedded list of the most common ones; a warning like the length check) and **passphrase generator** (embedded IT and EN word lists).
3. **iOS counterparts** of the secure screen and backup exclusion (with the first iOS build).
4. **Biometric unlock on Android**: a hardware-backed Keystore key usable only after fingerprint/face wraps a **device-local** copy of the unlock secret; needs Kotlin and a small plugin so the secret never passes through the WebView. Rules for any quick unlock: device-local only, never synced or in a backup, tied to `meta_version` so it is invalidated when the password changes or the key rotates, can be switched off and wiped in Settings, the master password always remains possible. Do after the real-phone tests.
5. **Key rotation** (new vault key, re-encrypt every row, `meta_version`++; other devices must unlock again), with the `kdf`-parameter upgrade path and a change of Argon2 parameters.

## Later (noted, not now)
- **Not for now, cost/benefit (2026-12-24):** bringing two choices made for Notes to the rest of the app. (1) The Tiptap editor for task descriptions: it would rewrite existing Markdown on edit (escaped `_`, HTML shown as text, images and footnotes lost with a basic setup) and need the toolbar, templates, shortcuts and checkboxes rebuilt. (2) Asking the user which version to keep on a sync conflict: tasks and vault stay as they are.
- Zip import/export from the phone (file picker / share sheet; the dialog plugin's save dialog on mobile is unverified). *Settings → Data → Backup and restore* is hidden on the phone until then.
- Restoring the vault from a zip **merging** it with the existing one (today it replaces it): reuse the sync rules.
- Notes: file attachments (pictures are already inside the note).
- Could be improved (2026-12-24): *Delete notes* and *Delete vault* act on this device only, like the other delete actions, so with sync on the other device brings the data back. The confirmation and the user guide explain how to delete everywhere. Revisit only if it proves awkward, and then for every section, not just one.
- Attachments sync on demand (by id + size/hash; a remote delete of a task must still clean the PC's attachment files). The phone does not receive them today.
- Views: Kanban grouping by tag; list virtualization; undoable dependency creation in the Gantt.
- Graph: node virtualization for large graphs, zoom/position saved across restarts, creating dependencies by dragging between cards, wrapping long columns into several, export as image / SVG, optional starry background in the dark theme.
- Tests for migrations and import/export on a temporary SQLite database.
- Small cleanup: remove `#![allow(dead_code)]` in `src-tauri/src/vault/mod.rs` once the Tauri commands use the whole module.

## Not planned
Autofill into other apps; "remember on this PC" quick unlock; per-field merge (of tasks or vault entries); a "Wi-Fi only on trusted networks" guard; propagating the deletion of a whole data set; a backup under a separate passphrase.
