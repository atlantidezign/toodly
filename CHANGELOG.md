# Changelog

All notable changes to toodly are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

The section of the version being released is used as the text of the GitHub release (see `scripts/release-notes.mjs` and `.github/workflows/release.yml`). To release: move the items from *Unreleased* under a new `## [x.y.z] - YYYY-MM-DD` heading, bump the version everywhere, tag `vx.y.z` and push the tag.

## [Unreleased]

## [1.7.0] - 2026-12-30

### Added
- **Reminders with toodly closed** (Android): they are scheduled in the system, for every data set, also the ones that arrived from the PC, and come back after a restart of the phone. Run `npm run android:setup` again before building the APK.
- **The PC is found again** when its address changes: it announces itself on the local network (mDNS) while syncing is allowed, and the phone looks for it when the known addresses do not answer. No need to pair again. Both ends need 1.7.0.
- **Old passwords**: *Password check* also flags passwords unchanged for a long time (2 years; choose 1, 3, 5 or *Never*).
- **Common master passwords** (`Password123!`, `123456789012`, a word repeated…) now ask for a confirmation, like short ones.
- **Passphrases**: the password generator can make a phrase of random words, Italian or English (4–10 words), and one can be suggested for the master password.

## [1.6.1] - 2026-12-30

### Added
- **Updates from the app** (PC): *Settings → Application → Check* looks for a newer version and **Install and restart** downloads it, verifies its signature, installs it and reopens toodly. Nothing is checked on its own. It works from this version onwards, with signed releases ([docs/UPDATES.md](docs/UPDATES.md)).
- **Settings → Data → Backup and restore**, one place to back up everything: choose among *To-do data*, *Passwords*, *Notes* and *App data* (remembered), run one part alone or all the selected ones now.
- *App data* carries all the app settings, including the automatic backup ones (frequency, folder, copies to keep) and *start with the system*, restored with *Overwrite*. Sync pairings stay on their device. A folder that does not exist on the computer is not used: the *Backup* window asks for another.
- The password vault can go into the zip backup, as its encrypted file (opening it needs the master password). *Import from zip* offers **Restore the passwords**.

### Changed
- **Automatic backup** moved from *Settings → Data* to the *Backup* window (*Settings → Data → Backup and restore*) and saves what is selected there. Everything is selected by default, so it now includes the password vault too, if you have one.
- A backup that contains the vault, or no data sets, has format 3, which older versions refuse.

### Fixed
- Restoring a backup did not bring back the vault visibility, the vault view and the sync frequency.
- After **Delete vault**, restoring a saved copy answered that a vault already existed.

## [1.6.0] - 2026-12-24

### Added
- Settings: **Delete notes** and **Delete vault** buttons, each with a double confirmation; they delete only what is on the device.
- **Notes**, a new entry in the sidebar (above *Vault password*): quick notes, the same in every data set, shared between PC and phone.
  - A note is one sheet with **formatted text** (pasted Markdown is recognised), **images** and **drawings** (mouse on the PC, finger or pen on the phone; pen, highlighter, eraser, colours, widths, undo). On the drawing area both finger and pen draw, two fingers scroll.
  - Title (optional), icon and colour, pinning, list or grid with thumbnails, search in title and text, sorting by date or title, 30-day trash. Opening a note does not change its date.
  - The open note uses the whole width of its window. *Text* / *Drawing* only switches mode; **New drawing** adds another area.
  - Saved automatically (the footer says so), also when closing a window or quitting from the tray.
  - The list uses the whole width, with two notes per row in a wide window. A bin button on each card and in the open note moves it to the trash, after a quick confirmation and with *Undo*.
  - Changed on two devices: toodly asks which version to keep, showing both (or *Decide later*: each device keeps its own).
  - *Turn into task*, *Copy as Markdown*, export to `.md` or PNG (desktop), global shortcut `Ctrl+Alt+N` and tray entry *New Note*, **Share → toodly** on Android.
  - Included in the zip backup. A backup that contains notes has format 2, which older versions refuse.
- **News from sync**: when a sync brings new or changed to-dos, notes or passwords, toodly tells you ("Arrived with sync: 2 to-dos, 1 password") and keeps count until you have seen them. A bell at the top lists them (click one to open it), unseen rows have a dot, and the number appears on the icons: `+3` on the taskbar (it takes precedence over the overdue/today counter), the number on the tray icon, and the app icon on Android. With no toodly window in front, the PC shows a system notification. Can be turned off in *Settings → Reminders*. Android: run `npm run android:setup` again before building (needed for the Android icon number and for *Share → toodly*).

### Fixed
- Reminders and automatic backup did not run when toodly was left only in the tray: the last window is now hidden instead of closed, and comes back as you left it.
- The button inside the messages at the bottom (*Undo*, *Redo*, *View*) did nothing.
- Android: *Settings* shows the *Application* section with the *About* button, which opens the dialog with the app version.

## [1.5.0] - 2026-12-06

### Added
- Password vault: **Password check**. It flags *reused* (red), *weak* (orange) and *predictable* (blue: the password contains the site name or is built like other ones, e.g. `site123abc`) passwords with icons in the list, a view of the flagged entries and an explanation in the entry panel. It runs in Rust on the device. Warnings are only suggestions: they can be ignored per entry and return if the password changes.
- Password vault (desktop): **quick copy** of user name and password and *open URL* on each row, **sortable columns**, and *Collapse all* / *Expand all* buttons.
- Password vault: *Favourites* can be collapsed like a group; what is closed and the sort order are remembered on each device.
- Sync: **connection status** in *Settings → Sync*. The phone shows whether the PC answers; the PC lists each paired device with its last contact, and the pairing QR closes with a confirmation as soon as the phone connects.
- Sync: an **indicator** that is always in sight once devices are paired. On the phone, a dot on the sync icon (green: the last attempt succeeded, red: PC unreachable); on the PC, a line at the bottom of the sidebar with the paired phone and its last contact (click to open the sync settings).
- Sync (phone): **automatic sync every 5 minutes** while the app is open (*Settings → Sync*: off, 1, 5, 15, 30 or 60 minutes); the side menu shows the time of the last sync.
- Sync (phone): **Sync now** button and the current **data set** (tap to switch) at the bottom of the side menu.

### Changed
- Sidebar: the *add several tasks from text* and *Statistics* buttons moved below *Filters*; *Settings* is now a full-width button with its label, above *New window*; light separator lines mark the sections, and the one under the logo lines up with the title bar.
- The *Vault password* entry moved to the bottom of the sidebar, after *Filters*, below a separator line.
- In the vault the title bar no longer shows the task tools (save status, search, undo, redo), and `Ctrl+K`, `Ctrl+Z` and `Ctrl+Y` do nothing there.
- Password vault (desktop): the list shows one row per entry with aligned columns (title, user name, URL, modified, group). The phone keeps the two-line layout.
- Password vault: *Address* is now called **URL**; in the entry panel it sits under the password and is listed even when empty.
- Password vault: group names use the accent colour and the *Favourites* label the colour of the stars.
- Sync: default device names now tell devices apart (*PC* plus the computer name, *Phone* plus the model). Names assigned automatically by earlier versions are updated; names you typed are kept. A changed name reaches the other device at the next contact.

### Fixed
- Android 17: pairing and sync timed out although the PC was reachable, because toodly did not declare or ask for the local network permission. The phone now asks for it (*Nearby devices*) when you pair or sync; the *PC unreachable* error lists every address and port tried.
- Android release builds: the app closed as soon as the camera opened to scan a QR code (pairing and two-factor codes); the code shrinker was removing classes needed by the barcode reader.
- Password vault: closed groups, sort order and ignored warnings (and the sync interval) are now also saved to a file in the app data folder: kept only in the webview storage, they could be lost when toodly was closed.
- The *Password vault* switch now stays on after closing and reopening toodly: it is also saved to a file in the app data folder, not only in the webview storage. If nothing was saved yet and a vault already exists, the *Vault password* entry is shown.
- Sync: after pairing, the phone could look empty because the PC's data arrived as a separate set while the empty first-run set stayed open. The phone now opens the PC's set by itself, and an unused empty set is no longer copied to the PC.

## [1.4.0] - 2026-11-28

### Added
- Vault CSV import reads the **Created** and **Last Modified** columns (the entries keep the dates of the source file); `Favorite` and `Expires` were already read.
- **Vault sync keeps what it overwrites**: if the same vault entry is edited on two devices between two syncs, the later edit still wins, but the replaced version (still encrypted) is kept for 30 days and can be restored as a new entry from *Vault security → Versions replaced by sync*.
- Sync with a PC and **two or more phones**: a row edited offline on one phone that reaches the PC late is now forwarded to the other phones too (the PC remembers when it received each row, not only the edit stamp).
- Android: the side menu's bottom buttons (Settings, Statistics…) are no longer hidden under the system Back/Home buttons (safe-area padding on the menu).
- Android: a quick *debug APK* recipe that installs without a keystore or USB (BUILDING.md).
- **Password vault** (Settings → Password vault, off by default; a *Vault password* entry then appears in the sidebar). An encrypted password manager, separate from the to-do data sets, with its own master password that never leaves the computer:
  - Entries with group, title, username, password, address, notes, **TOTP** (two-factor codes computed locally, with a countdown), icon and colour, favourite, password **expiry** (badges for expired / expiring within 14 days), creation and modification dates and a history of the last 10 passwords. Groups and sub-groups.
  - **Cryptography**: master password → Argon2id → key that wraps a random vault key; every entry is encrypted with XChaCha20-Poly1305 and bound to its own row. The database (`vault.db`) is opened only by the Rust backend; the interface never sees keys, and the list never carries passwords, notes or TOTP secrets.
  - Optional **recovery key** (shown once), change of master password, password generator (length, character classes, avoid ambiguous characters), automatic **lock** after inactivity (1 min – never) and when the last window closes to the tray, copy to the clipboard done by the backend with automatic **clearing** (15 s – never).
  - **Import** from CSV (Bitwarden, Chrome, Edge, Firefox, KeePass, KeePassXC; groups are created, duplicates skipped), **export** to plaintext CSV after re-entering the master password, and an encrypted **vault backup / restore** file. The normal toodly backup does not include the vault.
  - The master password should have at least 12 characters; a shorter one is accepted only after a *Weak password — use anyway?* confirmation (when creating the vault and when changing the password).
  - Design: [docs/DEVELOPER.md](docs/DEVELOPER.md) §9.

- **Android shell (experimental)**: on a phone (or with `?mobile=1` in a browser) toodly shows a touch layout — sidebar as a drawer, bottom bar with List / Kanban / Calendar, full-screen task panel, 3-day calendar. Desktop-only features (tray, shortcuts, autostart, several windows) are compiled out on mobile. The Android back button closes dialogs, the menu and the task panel before leaving. Build steps (Android, signed APK, and iOS on a Mac) in [docs/BUILDING.md](docs/BUILDING.md).
- **Password vault on the phone**: *Settings → Sync → Sync the password vault too* (on both devices) syncs the vault as ciphertext only — the master password is typed on each device and never travels. Changes, deletions and master-password changes merge by last writer; two unrelated vaults are reported and you choose which to keep. The phone has a compact vault (search, folders, full-screen detail, copy, TOTP, add/edit, camera scan of TOTP QR codes), blocks screenshots (`FLAG_SECURE`), disables Google backup of the app (`allowBackup=false`) and locks the vault after 30 s in the background. New command `npm run android:setup` applies the Android customisations (icons, secure-screen bridge, no backup) after `tauri android init`.
- **PC ↔ phone sync on the local network** (Settings → Sync): the PC listens, the phone pairs by scanning a QR shown on the PC (or pasting the one-time code) and the two keep all data sets identical in both directions, with last-writer-wins per row, deletions and clock-offset correction. Traffic is TLS with a self-signed certificate pinned at pairing. Timestamps use a hybrid logical clock, so a device whose clock is moved backwards still pushes its later edits. Attachments and device preferences are not synced; the vault only on request (next item). New columns/tables in the database: `updated_at` on every synced table, `_tombstones`, `_sync_meta` and triggers (installed when sync is used). Design and notes: [docs/DEVELOPER.md](docs/DEVELOPER.md) §10.

### Security
- A strict **Content-Security-Policy** is now set in `tauri.conf.json` (scripts, frames and network connections limited to the app itself; Markdown images from the web stay blocked).

## [1.3.6] - 2026-10-29

### Added
- **Due date shortcuts** in the task panel: below the *Due date* field, small buttons **+1d, +3d, +5d, +1w, +1m, +1y** (Italian: +1g, +3g, +5g, +1s, +1m, +1a) move the due date forward by 1/3/5 days, 1 week (7 days), 1 month or 1 year. Month and year steps keep the day of the month, or fall back to the last day of the target month. Disabled when the task has no due date; each button has a full description in its tooltip.
- **Quick create with group picker**: when groups exist, a task typed in the add bar (List, Graph, Orbit, Metro…) opens a small window to choose its **group** from a tree (arrow keys + Enter, double-click also works; the last group used is preselected), plus a **description** and the **priority**. Without groups the task is created at once. Tasks added to a specific group, or from a Kanban column, skip the window.
- **Create prompt** button in the task panel header: copies to the clipboard, as Markdown, the title, description and notes of the task and, for each sub-task (at any depth), the same fields.
- **Icon counter**: a small circle on the taskbar icon with the number of open tasks that are overdue or due today, summed over all data sets (in the toodly purple; `99+` above 99). Windows shows it as a taskbar overlay, macOS/Linux as the badge count. Updated every minute and after each change; Settings → Reminders → *Icon counter* turns it off.
- **Create prompt** can include the completed sub-tasks too (Settings → Prompt, off by default). By default only open sub-tasks are copied; when on, all are copied and each sub-task title carries a Markdown checkbox (`[ ]` to do, `[x]` done).

### Changed
- **List layout**: the round checkbox now comes before the expand arrow of tasks with sub-tasks, so the checkboxes of tasks at the same level line up on the left; sub-tasks are indented further to the right to stand out.
- **Settings window** is wider and laid out on two columns with sub-section headings (Appearance, List, Reminders, Economy / System, Shortcuts, Data).
- **Task panel title** has room for at least two lines and grows with the text; the long-title limit of the bulk import (the rest goes into the description) goes from 80 to 160 characters.
- **Reveal in views**: changing a property from the task panel that moves the task (date, group, list, priority, status…) now scrolls/pans the current view to it (Gantt, Graph, Orbit, Metro, Cork, Matrix, Grove, Kanban, Road, Ridge, Slot, Mosaic, Calendar, List). A task just created from the add bar is also revealed and, outside the List, its panel opens.
- The task checkbox circle now has a localized tooltip: *Complete* for open tasks, *Reopen* for completed ones (in all views).

### Fixed
- **Recurring tasks**: completing, reopening and completing again a repeating task no longer creates a further copy of the next occurrence when an open one already exists.

## [1.3.5] - 2026-10-20

### Added
- **Economy** (Settings → Economy, off by default): estimated money data per task. *Hourly rate*, *expenses* and *revenue* (both net of VAT) and a VAT rate on the revenue; **labour cost** = estimated duration × rate (only when a duration is set); gross revenue, VAT and **margin** are calculated. Each list has its own *currency*, default hourly rate and default VAT rate (22%). Amounts are stored in cents, formatted with the language's number format, and copied to recurring occurrences and templates; the multi-selection bar has an *Economy* button (only filled fields are applied, *Clear* empties them).
- **Group totals**: group rows in the List show the margin of everything inside (sub-groups and sub-tasks included), green or red, with the breakdown in the tooltip; lists with different currencies are never added together.
- **Amounts in the other views** (Settings → Economy → *Where to show amounts*, one switch per view): task chips (margin, or cost when there is no revenue) in List, Kanban, Gantt, Graph, Cork, Road, Mosaic and Slot and in the hover cards of Orbit, Metro, Matrix and Grove; group totals in Gantt, Graph, Orbit, Metro and Road; column totals in Kanban; day totals in the Calendar week view, Ridge and the *Today* / *Next 7 days* sections; net revenue per quadrant in Matrix; a new **Amount** size criterion in Mosaic; margin per list in the sidebar; an *Estimated economy* table in Statistics.
- **Budget view**: revenue, costs and margin by group and by month/week (with *Out of range*, *No date* and *Total* columns), period totals, a bar chart, a Margin/Revenue/Costs switch, a currency switch and **CSV export**. Amounts count on the task's due date.

### Changed
- **Estimated duration** is now a free field instead of a drop-down: type the **hours** (half an hour is `.5`, so `0.5`, `1.5`, `8`, `12`; dot or comma), arrows `↑`/`↓` change it by half an hour, empty means the default (30 minutes, or the time range when set). Values are rounded to the nearest half hour (minimum 0.5 h). Next to the field a localized reading shows what you typed in months, weeks, days, hours and minutes (e.g. `12` → *1 day and 4 h*), counting 1 day = 8 h, 1 week = 5 days, 1 month = 20 days. The same field replaces the drop-downs in the Slot tray and the Ridge day list. The same field is also in the multi-selection bar (*Duration*, with a *Default* button to reset) and templates now remember the estimated duration of the task and its sub-tasks (older templates keep the default). Stored values (minutes) are unchanged, no migration.

## [1.3.0] - 2026-10-19

### Added
- **Orbit view**: a radar of your tasks. *Today* sits at the centre, the rings are time bands (overdue, today, within 7 days, within 30 days, later, no date) and each group is a sector in its own colour: the closer to the centre, the more urgent. Dependencies are dashed arcs (red when late).
- **Metro view**: a subway map. One line per group, one station per task, time flowing left to right with a *today* marker; same-day tasks fan out above and below the line and dependencies are the interchanges between lines.
  Both views share the Graph interactions: same add bar, click to select and open the details panel, `Ctrl`/`Shift` multi-select, `↑`/`↓`, hover card with checkbox and quick actions, drag the background to pan, `Ctrl` + wheel / slider zoom, minimap, remembered position per set and a *Completed* toggle.
- **Orbit and Metro**: *Mermaid* export and copy buttons in the top-right toolbar, like Gantt and Graph. Metro exports a `flowchart LR` (one `subgraph` per line, stations chained by date, dependencies dashed, `done`/`doing`/`crit`/`late` classes); Orbit exports a `mindmap` (group → time band → tasks, nearest due date first; dependencies are not representable in a mindmap).
- **New views** (all with the Graph interactions: add bar, click / `Ctrl` / `Shift` selection, `↑`/`↓`, details panel, hover card with checkbox and quick actions, *Completed* toggle):
  - **Cork**: a cork board of sticky notes grouped by group. Drag the notes anywhere (the position is saved; several selected notes move together), strings for dependencies (red when late), *Rearrange* puts everything back by group.
  - **Road**: a road in perspective, one lane per group, time running to the horizon (1 week to 3 months). The wheel moves along the road, overdue tasks are in the foreground, tasks without a date or beyond the horizon sit in a side rail. Hover cards have ◀ ▶ to move the due date.
  - **Matrix**: importance (priority) by urgency (deadline) in four quadrants: *Do now*, *To plan*, *To squeeze in*, *Later*.
  - **Mosaic**: a tile grid (treemap) sized by priority, deadline proximity or both.
  - **Ridge**: the workload of the next 7 / 14 / 28 days as a mountain profile against a daily capacity (default 6 h, adjustable); peaks over capacity turn red. Click a day to see its tasks, shift them with ◀ ▶ and change their duration.
  - **Grove**: one tree per group; leaves are open tasks (colour = deadline proximity, size = priority), fruits are completed tasks and overdue tasks fall to the ground.
  - **Slot**: the day as a timeline (08:00–19:00 work hours highlighted as free slots). Tasks with a date and time are blocks you can drag (15-minute snap), resize from the bottom edge, nudge with ▲ ▼ or take off the schedule; tasks without a time wait in the *To schedule* tray (of the day, overdue, undated) and are dragged into a free slot or placed in the first one that fits with →, using their estimated duration.
- **Estimated duration** per task (Planning section of the details; default 30 minutes, or the time range when set), used by Ridge and Slot.
- **View switcher**: only the icon is always visible; the name shows for the active view or on hover.
- **Themes**: a new *Theme* setting (Settings → Appearance) combines with Light / Dark / System. *Default* is the classic look; *Material* (Material Design 3: tonal surfaces, pill buttons, large radii, elevation), *CRT* (green phosphors on black, system monospace font, glow, scanlines; always dark), and the palette themes *Nord*, *Solarized*, *Dracula*, *Gruvbox* (hard shadows, retro) and *Rosé Pine*, each with a light and a dark variant and its own shapes. The Graph group colours follow the theme. The font never changes (CRT uses the generic system `monospace`). New guide: [docs/THEMES.md](docs/THEMES.md) on creating and customising themes.
- **Graph view**: *Mermaid* export, like the Gantt. The button in the top-right toolbar saves a Markdown file with a ```` ```mermaid flowchart ```` diagram (groups and sub-groups as subgraphs, sub-task and dependency arrows), and the copy button puts it on the clipboard.

## [1.2.0] - 2026-10-18

### Added
- **Graph view**: groups, sub-groups, tasks and sub-tasks drawn as a tree on a pannable canvas. Same add bar as the List (task, template, group), same colours (priority, overdue, blocked), same quick actions, details panel, selection, drag & drop (reorder, move into a group, out of the groups) and live numbering. Groups use a rotating palette of 20 blue/violet tints (separate tones for the light and dark theme), collapse like in the List and the Gantt, and dependency arrows are drawn as in the Gantt. Drag the background to move around, `Ctrl` + wheel or the slider to zoom, minimap with the current view box.
- **Global search** (`Ctrl+K`) over titles, descriptions and tags, with list and priority filters.
- **Undo / redo** (`Ctrl+Z`, `Ctrl+Y`) for edits, completion, moves and deletions (also bulk), with an "Undo" notice after deleting.
- **Reminders** per task with system notifications (tray included), default time for tasks without a start time.
- **Today / Next 7 days** split into Overdue / Today / Tomorrow with task count and planned time.
- **Statistics** dialog (completed per week, overdue, average closing time, open tasks per list).
- **Gantt view**: zoom, drag and resize, dependency arrows, group summary bars, milestones, critical path, "late only" filter, dependencies created by dragging between bars, per-task "show in Gantt", Mermaid export (`.md` file or clipboard), row virtualization.
- **Start date** for tasks (defaults to the creation day).
- **Tags** (`#tag` / `+tag` in Quick Add, chips in the details, sidebar views, filter rule, search).
- **Richer recurrence**: weekdays, last day of the month, chosen days of the week, end date.
- **Task templates** (save a task with its sub-tasks, create new ones from it).
- **Attachment preview** (images, PDF, text).
- **Automatic backup** to a chosen folder (daily/weekly, keep the last N) and **`.ics` export**.
- **Keyboard**: arrows / Enter / Space in the list, shortcuts page (`?`); list density and interface size settings.
- First-start tour, explanatory empty states, save indicator, collapsible sections in the details panel.
- Automated tests (`npm test`).

### Changed
- Darker priority colours in the light theme; animations are skipped when the system asks for reduced motion.
- The details panel groups fields into Organization / Planning / content sections.

### Fixed
- Two windows opening the same data set no longer clash while migrating the database.
- "Days of the week" recurrence with an empty rule no longer behaves as Sunday.
- Full backups (ZIP export) wrote `format` instead of `formatVersion` in the manifest, so toodly rejected its own exports on import; the manifest now carries `formatVersion` 1.

## [1.0.1] - 2026-10-12

### Added
- Group counts in the list, with high-priority (red) and medium-priority (orange) badges.
- Title-case / upper / lower / clear buttons next to the task title in the details panel.
- Collapsed groups are remembered per list and per data set.
- Setting to show a progressive number for the tasks of each level.
- The current version is shown in the About dialog.

## [1.0.0]

### Added
- First public version: tasks, sub-tasks, dependencies, lists, groups, filters, List / Kanban / Calendar views, multi-window data sets, tray, Quick Add, backup and restore, Italian and English UI.

[Unreleased]: https://github.com/atlantidezign/toodly/compare/v1.7.0...HEAD
[1.7.0]: https://github.com/atlantidezign/toodly/compare/v1.6.1...v1.7.0
[1.6.1]: https://github.com/atlantidezign/toodly/compare/v1.6.0...v1.6.1
[1.6.0]: https://github.com/atlantidezign/toodly/compare/v1.5.0...v1.6.0
[1.5.0]: https://github.com/atlantidezign/toodly/compare/v1.4.0...v1.5.0
[1.4.0]: https://github.com/atlantidezign/toodly/compare/v1.3.6...v1.4.0
[1.3.6]: https://github.com/atlantidezign/toodly/compare/v1.3.5...v1.3.6
[1.3.5]: https://github.com/atlantidezign/toodly/compare/v1.3.0...v1.3.5
[1.3.0]: https://github.com/atlantidezign/toodly/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/atlantidezign/toodly/compare/v1.0.1...v1.2.0
[1.0.1]: https://github.com/atlantidezign/toodly/releases/tag/v1.0.1
[1.0.0]: https://github.com/atlantidezign/toodly/releases/tag/v1.0.0
