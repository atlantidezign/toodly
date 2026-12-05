# toodly — manual test checklist

Things to try by hand in the real app (`npm run tauri dev`, or an installer build) before a release. Automated checks first:

- [ ] `npm install`
- [ ] `npm test` (vitest, logic only)
- [ ] `npm run check` (svelte-check)
- [ ] `npm run build`
- [ ] `cd src-tauri && cargo check`

Known gaps and future work are in [ROADMAP.md](ROADMAP.md).

## Data and windows
- [ ] Migration of an existing data set (new columns: `tags`, `recur_until`, `milestone`, `remind_min`, `start_date`, `in_gantt`, `group_id`).
- [ ] Two windows opening the same database at once (`busy_timeout`, concurrent `ALTER`s).
- [ ] Backup (*Data*): automatic backup folder, *Run now*, pruning of old `toodly-auto-*.zip`; restore; `.ics` export opened in a calendar.

## Editing
- [ ] Add bar with groups: type a title + Enter → group window (↑↓ choose, Enter creates, Esc cancels); description and priority are applied; without groups the task is created at once; from a group's own add field or a Kanban column no window; opens the panel in Graph/Orbit/Metro, not in the List.
- [ ] Reveal: change due date / group / priority from the panel with the view scrolled elsewhere (Gantt, Graph, Orbit, Kanban, Calendar, Slot, Ridge…) and check that the view moves to the task; a task created from the add bar is shown too.
- [ ] *Create prompt* in the panel: paste into a text editor, check title, description, notes and sub-tasks (nested) in Markdown.
- [ ] Icon counter: with overdue / due-today tasks the taskbar icon shows the number (toodly purple, `99+` cap); it sums all data sets, drops when completing tasks, disappears at 0 or when switched off in Settings.
- [ ] Create prompt: default only open sub-tasks; with Settings → Prompt on, all sub-tasks with `[ ]` / `[x]`.
- [ ] List: the checkbox comes before the expand arrow, checkboxes of the same level line up, sub-tasks are indented further.
- [ ] Settings window: two columns with sub-section headings, one column when narrow.
- [ ] Task panel title: long title wraps on 2+ lines, Enter saves, the case buttons still work.
- [ ] Undo / redo (`Ctrl+Z`, `Ctrl+Y`): delete a task with attachments, undo, redo.
- [ ] Templates: save from a task with sub-tasks, use with another date, undo.
- [ ] Tags: `#tag` / `+tag` in Quick Add, tag view, tag filter.
- [ ] Recurrence: weekdays, last day of the month, chosen days, *Until*.
- [ ] Attachment preview (image, PDF, text); PDF may not work on Linux/webkit.

## Reminders and smart views
- [ ] Reminders and system notifications (also from the tray, also with several windows: no duplicates).
- [ ] *Today* / *Next 7 days* in sections; statistics; first-start tour (only with an empty data set).

## Appearance
- [ ] Density and interface size; shortcuts page (`?`); ↑ ↓ Enter Space in the list.
- [ ] Light theme: darker priority colours (red/orange/blue) look right.

## Gantt
- [ ] Milestones, critical path, *Late only*.
- [ ] Dependency by dragging from the round handle; keyboard (`Enter`, `Alt+←/→`).
- [ ] Many tasks (row virtualization above 120 rows).

## Graph
- [ ] Top bar (task, *Template*, *Group*) behaves like the List; hover on a group: *add task* (input row below the group, `Esc` cancels), *new sub-group*, *edit*.
- [ ] Move around by dragging the background; zoom with `Ctrl` + wheel, the slider and the arrows beside the minimap (the dash fits everything); the plain wheel scrolls.
- [ ] Minimap: shows the whole graph and the box of the current view; click to jump, drag the box.
- [ ] Group colours in light and dark theme (20 blue/violet tints, rotating on top-level groups; sub-groups, tasks and connectors inherit). Check the contrast of the white text on group nodes in the light theme.
- [ ] Task cards: priority-coloured checkbox, red date when overdue, dashed outline when blocked, completed dimmed, numbering (setting), sub-task counter, chevron to fold sub-tasks, quick actions on hover.
- [ ] Click opens the details panel; `Ctrl` / `Shift` + click selects several (bulk bar); ↑ / ↓ change task and the view scrolls to it; `Space` completes.
- [ ] Drag & drop: card above/below another (reorder, also among sub-tasks), card onto a group (move), group onto a group (nest), bottom strip (out of all groups); auto-scroll at the edges; `Ctrl+Z` undoes.
- [ ] Groups fold/unfold (state shared with the List and the Gantt); *Collapse all* / *Expand all*; *Completed* shows/hides finished tasks.
- [ ] Dependency arrows (dashed, red when late); the *No group* node appears only when there are ungrouped tasks.
- [ ] Hundreds of tasks: smoothness; switch view and come back (zoom and position are kept while the app is open).

## Strict Content-Security-Policy (added with the vault, V1.2)

Run `npm run tauri dev` and, after that, a release build (`npm run tauri build`) and check that nothing broke:
- [ ] The app starts, every view (List, Kanban, Calendar, Gantt, Graph, Orbit, Metro, Cork, Matrix, Mosaic, Ridge, Slot, Road, Grove, Budget) renders; fonts (Quicksand) load.
- [ ] Theme switching (light / dark / system, Material, CRT) works, including at startup (the inline theme script in `app.html`).
- [ ] Attachments: add an image and a **PDF**, open the preview (it uses `blob:` in an `<iframe>`).
- [ ] Markdown notes render; an `<img>` pointing to a web URL is **not** loaded (blocked by design).
- [ ] Notifications / reminders, tray menu, quick-add window, multi-window, drag & drop still work.
- [ ] If anything fails, look at the console (DevTools in dev) for "Refused to …" CSP messages and report them; emergency rollback: `"csp": null` in `src-tauri/tauri.conf.json`.

## Vault

Backend:
- [ ] `cd src-tauri && cargo test --lib vault` passes (82 tests); also `cargo test --lib vault --release` (the dev-only tests are skipped).
- [ ] A master password shorter than 12 characters (when creating the vault and when changing it) shows the *Weak password* warning; *Cancel* keeps the form, *Use anyway* creates/changes it and the short password then unlocks. An empty one cannot be submitted.
- [ ] An old `vault-dev.db` (from before this change) is picked up as the vault with its short password.

List and password check:
- [ ] Sort by each column heading (both directions); close some groups and *Favourites*, leave the vault, restart toodly: same state.
- [ ] Row buttons copy user name / password and open the URL without opening the panel.
- [ ] Two entries with the same password (red), a short one (orange), `site123abc` on two different sites (blue); *Ignore* hides the icons, changing that password brings them back.
- [ ] *Collapse all* / *Expand all* include *Favourites*; the panel lists the URL under the password (— when empty).
- [ ] Phone: the shield button shows the flagged entries; rows show the icons.

Setup and lock screen:
- [ ] Installed app: switch *Password vault* on, quit immediately (tray → Quit), reopen: *Vault password* is in the sidebar. Switch it off, quit, reopen: it stays hidden.
- [ ] Settings → *Password vault*: the switch shows *Vault password* in the sidebar; the lock-timeout and clipboard selects appear. Switching it off while unlocked locks the vault and leaves the vault view.
- [ ] First use: create the vault (strength bar, mismatch message, minimum length); with *recovery key* ticked a dialog shows the key once and *Continue* stays disabled until the box is ticked.
- [ ] Wrong password → *Wrong password* and the field clears. Unlock with the recovery key (and a wrong key). Several windows open: unlocking in one is reflected after a refresh/lock event in the others.
- [ ] Idle lock: set 1 minute, do nothing → locks, the list disappears and the lock screen returns (also in a second window). Moving the mouse or typing postpones it. Closing the last window to the tray locks it.

Entries:
- [ ] New entry (all fields, icon and colour, expiry, group), edit, delete (confirmation), favourite (appears in *Favorites*). Generator: length, classes, ambiguous characters; regenerate.
- [ ] TOTP: paste a base32 secret and an `otpauth://` link (algorithm/digits/period kept); the code matches an authenticator app and the ring counts down and refreshes at the period boundary. An invalid secret shows an error on save.
- [ ] Password change records the old one under *Previous passwords* (max 10). Expiry badges: past (red), within 14 days (amber), none otherwise.
- [ ] Groups: create, nest, rename, delete (contents move up), cannot move a group into itself or a descendant. Search by title, username and URL.
- [ ] Copy password/username/TOTP/notes: toast, paste works, the clipboard is cleared after the configured time **only** if you did not copy something else meanwhile. *Open in browser* opens http/https only.
- [ ] The notes show `<b>x</b>` and Markdown literally (no rendering).

Security, import, export, backup:
- [ ] Change master password (wrong current one is rejected, new one must meet the minimum), then lock/unlock with the new one. New recovery key invalidates the old one.
- [ ] Import CSV from Bitwarden, Chrome, Firefox and KeePassXC exports: entries, folders (`Root/` stripped), TOTP and notes arrive; importing the same file twice adds nothing. Delete the CSV afterwards.
- [ ] Export CSV: needs the master password (wrong one is rejected); the file re-imports into a new vault with the same data.
- [ ] Backup → file; Restore on the same vault (replaces and locks; unlock with the backup's password). With no vault present (delete `vault.db`) restore recreates it.
- [ ] *Export all…* (data sets zip) does **not** contain the vault; *Delete all data* leaves the vault in place.

## Mobile layout (try first in a desktop browser with `?mobile=1`, then on the phone)
- [ ] Narrow window / phone: the bottom bar switches List, Kanban, Calendar; the menu button opens the sidebar (lists, tags, filters) and choosing an item closes it.
- [ ] Tap a task: the panel opens full screen; the close button returns to the list. Edit title, due date, status; tick a task from the list.
- [ ] Quick-add at the top of the list works with the on-screen keyboard (the field stays visible). Safe areas (notch, gesture bar) do not cover the bars.
- [ ] Calendar shows 3 days (Days) or the month (Month); the arrows and *Today* move the range.
- [ ] Settings on the phone: no autostart, tray, badge or shortcuts; the Sync section is there.
- [ ] Android only: the back button closes, in order, an open dialog/menu, the sidebar, the task panel, then goes back to List, then exits; rotation, dark theme, text scale.

## Sync (PC ↔ phone, same Wi-Fi)
- [ ] Emulator only: on the PC type `10.0.2.2` in *PC address* before pairing (see BUILDING.md).
- [ ] PC: Settings → Sync → *Allow syncing* on; the Windows firewall asks once → allow on private networks. *Pair a device* shows a QR and a code.
- [ ] Phone: Settings → Sync → *Scan the PC's QR* (allow the camera) → it pairs; or paste the code and press *Pair* (the emulator has no real camera: paste there). It then syncs by itself; the PC data sets appear and, on a fresh phone, the PC set with the tasks opens by itself (message *Data received from the PC*); the PC does **not** gain an empty set.
- [ ] Device names: the PC is called *PC* + computer name, the phone *Phone/Telefono* + model; a name you typed stays after an update. Rename one side, sync: the other shows the new name.
- [ ] Status: with the PC pairing QR open, scan it → the QR closes with a confirmation and the phone is listed with a green dot and last contact. On the phone, Settings → Sync shows a green dot; close toodly on the PC and reopen the settings → red dot.
- [ ] Indicator: with a phone paired, the PC sidebar shows it with the last contact (green dot right after a sync, grey after five minutes); a click opens Settings at *Sync*; no line without paired phones. On the phone the arrows icon gets a green dot after a sync, red with toodly closed on the PC.
- [ ] Automatic sync: set *Every minute*, change a task on the PC and leave the phone open and untouched → it arrives within about a minute and the time of the last sync in the side menu advances. *Off* → nothing arrives until you sync by hand. The choice survives a restart.
- [ ] Vault: close two groups and *Favourites*, change the sort column, then quit toodly from the tray at once and reopen → all as you left it (also on the phone after closing the app; the same for the automatic sync interval).
- [ ] Phone side menu: *Data set* shows the open set and switches it; *Sync now* works from there.
- [ ] Edit a task on the phone, press *Sync now* (top bar): it appears on the PC without restarting (the open set reloads). And the other way round.
- [ ] Delete a task on one side → it disappears on the other. Edit on one side and delete on the other: the later action wins.
- [ ] Wrong or expired code → clear error; a second use of the same code is refused. *Remove* the phone on the PC → the phone's next sync says it is not authorised.
- [ ] PC off or another network → the phone does not complain at start-up; *Sync now* shows an error.
- [ ] Create a data set on the phone → it appears on the PC. Delete it on one side → it stays on the other.
- [ ] Phone clock a few minutes off: the most recent edit still wins.
- [ ] Phone clock moved *back* (e.g. one hour, in Android date settings) after a sync: edit a task, *Sync now* → the edit reaches the PC; then edit the same task on the PC and sync → the PC's later edit wins.
- [ ] Two phones paired with the same PC (needs a second phone or the emulator): sync phone A; on phone B go offline, edit a task, then back online and sync B, then sync A again → A shows B's edit (also for a deletion done on B).
- [ ] Attachments are not synced.

## Vault on the phone (and vault sync)
- [ ] Both devices: Settings → Sync → *Sync the password vault too* on. Phone *Sync now*: the *Vault password* item appears in the menu by itself; opening it asks for the master password **typed on the phone**; the same entries are there.
- [ ] Add an entry on the phone → *Sync now* → on the PC it appears (the vault view refreshes without locking if only entries changed). Edit/delete on the PC → phone.
- [ ] Change the master password on the PC → sync → the phone locks; the old password is refused, the new one works.
- [ ] Only one side on → the other says the vault is not synced until it is turned on there. A locked PC still syncs.
- [ ] Two different vaults (created separately on each device) → conflict message with *Use the other device's vault…*; after confirming, the phone gets the PC's vault.
- [ ] Phone UI: list, search, folders; tap an entry → full-screen detail (password dots, show, copy, TOTP countdown); back button closes the detail, then leaves the vault. Copy clears the clipboard after the configured time.
- [ ] Android: screenshots of the vault are black/refused and the recent-apps thumbnail is hidden (`FLAG_SECURE`); leaving the app for more than 30 s locks the vault; after `npm run android:setup` the manifest has `allowBackup=false`.
- [ ] Edit the same entry on the PC and on the phone (without syncing in between), then sync: the later edit wins on both; *Vault security → Versions replaced by sync* (on the device that lost) lists the other version; *Restore* creates it as a new entry; *Delete* removes it. A normal edit on one side only leaves the list empty.
- [ ] Add an entry on the phone with *Scan the QR* for the TOTP secret (real phone camera).

