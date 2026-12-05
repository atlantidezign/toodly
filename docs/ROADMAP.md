# toodly — roadmap and known limitations

What is not done yet, what is known to be imperfect, and what could come next. For the checklist of things to try by hand before a release see [MANUAL_TESTS.md](MANUAL_TESTS.md); for what each version contains see the [changelog](../CHANGELOG.md).

## 1. Still to do

- [ ] Run `cargo check` in `src-tauri/`: two commands were written without being compiled — `prune_backups` (`backup.rs`) and `read_attachment` (`attachments.rs`) — plus the notification plugin registration in `lib.rs`.
- [ ] Run the app (`npm run tauri dev`) and go through [MANUAL_TESTS.md](MANUAL_TESTS.md): none of the recent features (including the Graph view) has been exercised inside the real app yet. The frontend is verified only by `npm test`, `npm run check` (svelte-check) and `npm run build`.
- [ ] Add `npm test` and `npm run check` to the GitHub workflow `release.yml`.
- [ ] Commit and push (`_wip` and `*.rar` are already in `.gitignore`).

### Planned: password manager and Android + LAN sync
Open work: [plans/TODO.md](plans/TODO.md); design of the vault in [DEVELOPER.md §9](DEVELOPER.md). All design decisions are taken. The desktop vault (V1.x), the Android shell and the PC ↔ phone sync (phases 0–3) are coded; the Android build runs in the emulator, a real phone and iOS are still to be tried.
- [x] Vault V1.1: Rust core (crypto, store, policy, TOTP, generator, `Vault` service) with 53 tests — see DEVELOPER.md §9. **Compile the whole app and run `cargo test --lib vault` on Windows.**
- [x] Vault V1.2: Tauri commands, global state, auto-lock, Rust-side clipboard, strict CSP (**test the CSP by hand**, see MANUAL_TESTS.md).
- [x] Vault V1.3: vault UI (lock screen, folder tree, list, detail drawer, editor, generator, TOTP ring), Settings flag and timeouts, i18n IT/EN. **Try it in the real app** (MANUAL_TESTS.md → Vault).
- [x] Vault V1.4: CSV import/export (Bitwarden, Chrome, Firefox, KeePass), vault backup/restore, docs. Postponed: a vault copy inside the zip backup, "remember on this PC" unlock, passphrase generator.
- [x] Vault list in columns (sorting, quick copy, remembered folding) and local password check (reused, weak, predictable) — **try it in the real app** (MANUAL_TESTS.md → Vault).
- [x] Android phase 0: `cfg(desktop)` gating, `mobile_entry_point`, capabilities split, `tauri.android.conf.json`. Desktop build and tests pass; **the Android target was never compiled**.
- [x] Android toolchain set up; the app builds and runs in the emulator (see [BUILDING.md](BUILDING.md)). Still to do: a real phone, Wi-Fi sync with the PC, the QR camera scan — [MANUAL_TESTS.md](MANUAL_TESTS.md) *Mobile layout* and *Sync*.
- [ ] iOS: never built (needs a Mac); same code as Android, see BUILDING.md.
- [x] Android phase 1: mobile companion UI (List, Kanban, Calendar; Today from the drawer). Checked in a headless browser only.
- [x] Android back button (closes dialogs/drawer/task panel, then exits).
- [ ] Android phase 1.5: zip import/export stopgap (not done).
- [x] Sync phase 2: `updated_at` + tombstones + triggers, merge engine in Rust (17 tests).
- [x] Sync phase 3: PC server, pinned TLS, pairing by code (QR shown on the PC), Sync settings, reload event, automatic sync on the phone (15 tests, including two devices over loopback).
- [x] Sync: the phone scans the pairing QR with its camera (barcode-scanner plugin; untried on a device).
- [ ] Sync: mDNS discovery — left out; the pairing code carries the address.
- [x] Sync: a clock moved backwards no longer delays the push of later edits (hybrid logical clock, see DEVELOPER.md §10).
- [x] Vault V2: sync of the vault store (opt-in on both devices, ciphertext only, conflict choice) — 10 tests; untried on a real phone.
- [x] Vault V3: phone vault UI, `FLAG_SECURE` bridge, `allowBackup=false` (`npm run android:setup`), lock after 30 s in the background, QR scan for TOTP — untried on a device.
- [x] Sync with two or more phones (late rows forwarded) and vault overwritten-version safety net — untried on devices.
- [ ] Priorities for what is next: see [plans/TODO.md](plans/TODO.md) (real-phone tests → native reminders, Gantt/Budget on the phone, mDNS → APK job). Later: zip from the phone, attachments sync. Not planned: autofill.

## 2. Known limitations

### General
- **List virtualization**: only the Gantt renders rows around the visible area; the List does not (drag & drop and variable row heights make it risky to change without being able to try it).
- **Kanban by tag**: tags show on the cards, but there is no column-per-tag grouping.
- **English translations**: every key exists, but they have not been reviewed by a native speaker.
- **Reminders** are checked only for data sets open in a window, and only while toodly is running (tray included).
- **Automatic backup** runs only while the app is running; its settings are per computer (they are not part of the backups).
- Creating a dependency by dragging in the Gantt cannot be undone with `Ctrl+Z`.
- *Last day of the month* recurrence: the first occurrence is the due date you set; from the next one on it is the end of the month.
- **Automated tests** cover pure logic only (dates, quick-add, tags, views/filters, `.ics`, Graph layout). There are none for the database, migrations, import/export, the store or the components.

### Graph view
- No node virtualization: every node is in the DOM, so very large graphs (hundreds of tasks) may be slow.
- The background is a dot grid (no starry sky); zoom and position are remembered only while the app is open, not across restarts.
- The open/closed state of the *No group* node is not saved (real groups share their state with the List and the Gantt).
- Sub-tasks whose parent is not in the current view appear under *No group*, as in the List.
- Dependencies cannot be created from the Graph (use the details panel or the Gantt).
- The plain mouse wheel scrolls the canvas; zoom is `Ctrl` + wheel (or the slider).
- The layout is a single column per level; groups with a very large number of direct children make a tall column.

## 3. Ideas for later

- Kanban grouping by tag.
- List virtualization.
- Tests for migrations and import/export on a temporary SQLite database.
- Graph: node virtualization for large graphs, zoom/position saved across restarts, creating dependencies by dragging between cards, wrapping long columns into several, export as image / SVG, optional starry background in the dark theme.
- Undoable dependency creation in the Gantt.
- Android port and LAN sync between PC and phone: shipped, open work in [plans/TODO.md](plans/TODO.md).
- Password manager ("vault"): shipped, open work in [plans/TODO.md](plans/TODO.md).
