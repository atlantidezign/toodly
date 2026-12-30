# toodly — developer guide

This document describes how toodly is built: architecture, data model, the frontend/backend contract, persistence files and the conventions to follow when contributing. For the list of user-visible features see [FEATURES.md](FEATURES.md); for build and packaging see [BUILDING.md](BUILDING.md); for the end-user manual see [USER_GUIDE.md](USER_GUIDE.md).

## 1. Architecture overview

toodly is a [Tauri v2](https://tauri.app) desktop app:

- **Frontend**: SvelteKit (Svelte 5 runes, SPA via `adapter-static`, `ssr = false`), Tailwind CSS v4, bits-ui headless components, Motion One for animations. The build output (`build/`) is served by Tauri as the web content.
- **Backend**: Rust (`src-tauri/`). It is deliberately thin: windows, data-set registry, tray, global shortcut, attachments and zip backup. It does **not** own the task data. The one exception is the password **vault** (`src-tauri/src/vault/`, section 9): its own SQLite file, opened only from Rust, because the keys and secrets must never reach the webview.
- **Storage**: SQLite through `tauri-plugin-sql`. All queries and the schema live in the **frontend** (`src/lib/db.ts`, `schema.ts`, `store.svelte.ts`), because every data set is a separate DB file with a dynamic name and the plugin's built-in migrations require a fixed name.

```
┌────────────── window "w-…" (webview) ──────────────┐        ┌────────── Rust backend ──────────┐
│ SvelteKit UI  ⇄  store.svelte.ts  ⇄  SQLite (plugin)│        │ windows.rs  layout, data sets    │
│        │                                            │ invoke │ lib.rs      tray, shortcut, exit │
│        └── windowing.ts / datasets.ts / backup.ts ──┼───────▶│ backup.rs   zip export/import    │
│                                                     │◀───────│ attachments.rs  files on disk    │
└─────────────────────────────────────────────────────┘ events └──────────────────────────────────┘
```

Key ideas:

1. **Data sets, not windows, own data.** A set is a SQLite file (`ds-<id>.db`) that exists independently from windows. A window is assigned exactly one set at a time, and a set can be open in at most one window.
2. **Windows are described by `WinState`** (label, route, geometry, maximized, set id, sidebar width) and persisted by the backend in `windows.json`.
3. **Navigation state lives in the URL query string** (`scope`, `mode`, `sort`, `group`, `cal`, `gz`, `d`). The frontend reports the route to the backend (`report_route`) on every navigation, so views are restored on restart.
4. **The backend never produces user-facing text**: it returns codes (`NAME_TAKEN`, `NAME_REQUIRED`, `UNSUPPORTED_VERSION:<n>`…) that the frontend translates. The only exception is the tray menu, which has its own table in `lib.rs`.

## 2. Repository layout

```
src/
  app.html, app.css          shell and Tailwind theme tokens
  hooks.ts                   reroute /index.html → /
  routes/
    +layout.svelte           app shell: sidebar, resizer, dialogs, window bootstrap
    +layout.ts               ssr = false, prerender = false
    +page.svelte             current view (list / kanban / calendar / gantt / graph / orbit / metro)
  lib/
    store.svelte.ts          reactive state + all DB writes
    db.ts                    per-set DB connection cache, exec/select helpers
    schema.ts                SQLite schema + idempotent migration
    workspace.ts             wipe a data set (attachments + rows)
    datasets.ts              data-set registry client (list/create/rename/delete/assign)
    backup.ts                zip export/import (versioned manifest)
    windowing.ts             window helpers, data-changed events, report_route…
    nav.svelte.ts            query-string navigation state, global UI state, toasts
    views.ts                 scopes, filter rules, sorting, sort-key math
    quickparse.ts            Quick Add syntax (!priority @date #list)
    bulk.ts                  bulk text / Markdown import parser
    exportmd.ts              list → Markdown export
    markdown.ts              Markdown rendering (marked + DOMPurify)
    dnd.svelte.ts            drag & drop with Pointer Events
    selection.svelte.ts      multi-selection state
    groupui.svelte.ts        collapsed groups per data set + view (localStorage)
    components/GanttView.svelte   Gantt: tree (groups/tasks) + timeline, drag/resize bars, dependency arrows
    exportgantt.ts           Gantt → Mermaid (.md) export
    themes.css               (src/) theme blocks: colours, shapes, shadows, Graph group tints; see THEMES.md
    exportgraph.ts           Graph → Mermaid (.md) export (save dialog; the pure `graphToMermaid` lives in graph.ts)
    components/GraphView.svelte   Graph: canvas (native scroll + scaled world), minimap, zoom, drag & drop; GraphGroup / GraphTask are its nodes
    maps.ts                  Orbit + Metro: shared pure helpers (root group per task, colours, breadcrumb, label picking, polar coordinates)
    orbit.ts / metro.ts      Orbit radar and Metro subway layouts + `orbitToMermaid` / `metroToMermaid` (pure; tests/maps.test.ts); exportmap.ts saves them
    cork.ts / road.ts / matrix.ts / mosaic.ts / ridge.ts / grove.ts / slot.ts   layouts of the other views (pure; tests/maps.test.ts); `tasks.board_x/board_y` (Cork) and `tasks.duration_min` (Ridge/Slot, minutes, default 30; edited with `DurationField.svelte`, conversions and localized text in `duration.ts`, tests in tests/maps.test.ts) are the only added columns
    components/CorkView.svelte, RoadView.svelte, MatrixView.svelte, MosaicView.svelte, RidgeView.svelte, GroveView.svelte, SlotView.svelte   views built on MapCanvas/MapNode where they are canvases
    money.ts / budget.ts     Economy (opt-in, Settings → Economy): amounts in cents, labour cost = duration × rate, VAT on revenue only, per-group totals by currency (`economyByGroup`), the Budget view model (`buildBudget`) and CSV; pure, tests in tests/maps.test.ts. Columns: `tasks.rate_cents/expense_cents/revenue_cents/vat_rate`, `lists.currency/rate_cents/vat_rate` (additive, no export-format bump)
    economy.svelte.ts        `ecoShow(view)` (Economy flag + per-view switches in `uiprefs.economyOff`), per-group totals of the current scope (`eco.scoped`, lazy), `chipOf` / `sumOf` / `groupMoney`; components/MoneyChip.svelte is the pill shown in the views
    components/BudgetView.svelte, MoneyField.svelte   the Budget view; amount input (also used in the task panel, list editor and multi-selection bar)
    components/OrbitView.svelte, MetroView.svelte   the two views; MapCanvas (pan/zoom/minimap), MapNode (bubble + hover card), MapBar (add bar) are shared
    graph.ts                 Graph: pure layout (nodes, connectors, palette, dependency curves), unit-tested in tests/graph.test.ts
    uiprefs.svelte.ts        UI preferences (task numbering) in localStorage
    layoutui.svelte.ts       per-window sidebar width
    theme.svelte.ts          light / dark / system
    i18n.svelte.ts, en.json  translations
    dates.ts, ids.ts, motion.ts, types.ts
    components/              views, drawer, editors, dialogs
src-tauri/
  src/main.rs                entry point
  src/lib.rs                 plugins, tray, global shortcut, window events, lifecycle
  src/windows.rs             window state, data-set registry, Quick Add, exit logic
  src/update.rs              update check and signed install (docs/UPDATES.md)
  src/backup.rs              zip export/import
  src/attachments.rs         attachment copy/open/delete, external links, text file save
  capabilities/default.json  permissions granted to all windows
  tauri.conf.json            app config (windows are created from Rust, none declared)
docs/                        documentation
.github/workflows/           CI installers build
```

## 3. Data model

Defined in `src/lib/schema.ts` (all steps are idempotent and run every time a set is opened). Ids are UUID strings (`uid()` in `ids.ts`); timestamps are ISO strings; `sort` is a floating-point key.

| Table | Purpose | Notable columns |
|---|---|---|
| `lists` | Colored task lists | `name`, `color`, `sort` |
| `task_groups` | Tree of groups / sub-groups | `parent_id` (self FK, `SET NULL`), `name`, `sort` |
| `tasks` | Tasks and sub-tasks | `list_id`, `group_id`, `parent_id` (cascade), `title`, `description` (Markdown), `completed`, `completed_at`, `priority` 0–3, `status` `todo\|doing\|done`, `in_gantt` 0/1 (default 1: show in the Gantt), `start_date` `YYYY-MM-DD` (Gantt start; `NULL` = creation day, see `taskStart()` in `dates.ts`), `due_date` `YYYY-MM-DD`, `start_time`/`end_time` `HH:MM`, `recurrence` `none\|daily\|weekly\|monthly\|yearly`, `sort` |
| `notes` | Note feed of a task | `task_id`, `text`, `created_at` |
| `attachments` | Files attached to a task | `task_id`, `name`, absolute `path`, `size` |
| `filters` | Saved custom filters | `match_mode` `and\|or`, `rules` (JSON array of `{field, op, value}`) |
| `task_deps` | Dependencies | `(task_id, depends_on_id)` primary key, cascade |

`TABLES` in `schema.ts` lists the tables in dependency order; export, import and wipe rely on it. `group_id`, `in_gantt` and `start_date` were added later via a guarded `ALTER TABLE` (`start_date` is back-filled once with the local creation day, never after `due_date`), which is the pattern to follow for new columns (check `PRAGMA table_info` first, since `ALTER` is not idempotent).

**Invariants** enforced by the store:

- Every set has at least one list ("General" by default) and no task is without a list (`ensureDefaultList`).
- Group names are unique per set (case-insensitive); data-set names are unique and required (validated in Rust).
- Dependencies cannot form cycles (`wouldCycle`). A task is *blocked* while any prerequisite is not completed.
- Completing a recurring task with a due date creates the next occurrence (`spawnNextOccurrence`).

### Filter rules

`Rule = { field, op, value }` with `field` ∈ `priority | due | list | status | completed | title | blocked`. Operators: `=`/`!=` for all, `>=`/`<=` for priority. `due` values: `none`, `any`, `overdue`, `today`, `tomorrow`, `next7`, `date:YYYY-MM-DD`. Evaluation is in `views.ts` (`ruleMatches`, `filterMatches`); `match_mode` chooses AND/OR.

### Scopes

`nav.scope` is one of the smart views (`today`, `next7`, `important`, `all`), `list:<id>` or `filter:<id>` (`views.ts → inScope`). The legacy `inbox` scope is redirected to `today`.

## 4. Frontend

### State and writes

`store.svelte.ts` exports a singleton `store` (Svelte 5 runes). `reload()` loads every table; reads are derived in memory. Writes are **optimistic and serialized**: the in-memory state is updated first, then the SQL runs in a queue through `write()`; on failure the store reloads from the DB. After a successful write the window emits `data-changed` (`windowing.ts`) so other windows on the **same set** reload (debounced, 60 ms). Because a set is normally open in one window, this mainly serves the Quick Add bar.

Manual ordering uses `sort` keys placed between neighbours (`sortBetween` in `views.ts`), renumbering when the gap becomes too small.

### Window bootstrap (`+layout.svelte`)

1. `initTheme()`, `initLang()`, `initSidebar()`.
2. `window_dataset` (backend) returns the set assigned to this window; if present it is opened (`setWorkspace`, `store.reload()`, window title), otherwise the **set picker** is shown.
3. `window_ready` tells the backend to show the window (windows are created hidden to avoid a white flash; a 3.5 s timer is the fallback).
4. A `$effect` calls `report_route` whenever the query string changes.

### Quick Add

The `quick` window (`/?quick=1`) is a transparent, always-on-top, undecorated webview created at startup and shown by the global shortcut. The backend picks the target set (last active window with a set) and sends the `quick-show` event; the task is written directly into that set's DB and the other windows are notified with `data-changed`.

### Drag & drop

Native HTML5 drag & drop is disabled (`disable_drag_drop_handler`); `dnd.svelte.ts` implements it with Pointer Events and is shared by list, Kanban, calendar and group re-parenting.

### Markdown

`markdown.ts` renders with `marked` and sanitizes with `DOMPurify`. `MarkdownEditor.svelte` provides the toolbar, shortcuts, list continuation, templates and clickable checklists.

### Internationalization

- Use `t('Italian source text', { param })` from `i18n.svelte.ts`. **The key is the Italian text**; English translations go in `src/lib/en.json`. Missing keys fall back to the key itself.
- Never hardcode user-visible strings. Placeholders use `{name}`.
- The language is stored in `localStorage` (`toodly.lang`) and mirrored to the backend (`set_language`) for the tray menu.
- Dates and month names use `Intl` through `locale()`.

### Local preferences

Stored in `localStorage` with the `toodly.` prefix (backup selection, theme, language, task numbering, reminders, default reminder time, tour done, collapsed detail sections, collapsed groups, legacy sidebar width). They are included in the backup manifest (`prefs`) and cleared by "Delete all data".

## 5. Backend (Rust)

### Persistence files (app data dir, e.g. `%APPDATA%\app.toodly.desktop`)

| File | Content |
|---|---|
| `ds-<id>.db` (+ `-wal`, `-shm`) | One SQLite database per data set |
| `toodly.db` | Legacy database, adopted as the set with id `main` ("Main data") |
| `datasets.json` | Registry: `[{ id, name, created_at }]` |
| `windows.json` | Layout: `[WinState]` |
| `lang.txt` | Language for the tray menu |
| `news.json` | Items arrived with sync and not seen yet (`sync/news.rs`, §10) |
| `pref-vault-view.json`, `pref-sync-every.json` | Device preferences also kept on file (`prefs.rs`, `filepref.ts`): webview storage may not reach disk when the app quits |
| `attachments/<task>/…` | Attachment files |

`WinState` (`windows.rs`): `label`, `route`, `x`, `y`, `w`, `h` (physical pixels), `maximized`, `ws` (data-set id, optional) and `sidebar` (sidebar width, optional). New optional fields must use `#[serde(default)]` so older `windows.json` files keep loading.

### Window lifecycle

- `create_window` registers the `WinState` first, builds the webview **hidden**, applies saved size/position (only if the rectangle is sufficiently visible on one of the current monitors, otherwise the window is centered) and maximizes if needed.
- `capture_geometry` runs on `Moved`/`Resized`, ignores minimized and fullscreen windows (Windows reports bogus coordinates) and stores the *restored* geometry when maximized. Saving is debounced (700 ms, `schedule_save`).
- `restore_windows` recreates every saved window on start. With `--autostart` and no saved windows the app stays in the tray.
- `forget_window` drops a closed window from the layout, unless the whole app is quitting (the layout is kept then).
- Closing the last window is intercepted: the backend emits `close-confirm`, and the frontend answers through `close_choice` (quit, or hide the window and stay in the tray). The hidden window (`WinState.tray`) stays alive because reminders and automatic backup run in it: the tray click and *Open New Window* bring it back, `--autostart` restores it hidden, a normal start shows it. The system slows the timers of hidden pages, so a reminder can be up to about a minute late there.
- A **single-instance** plugin brings the last active window to the front when a second instance starts.

### Data-set resolution (`resolve_dataset`)

A window gets a set when: it has a candidate (saved or requested) that exists and is not open elsewhere; or it is the first, new window and there is zero or one set (zero → one is created). Otherwise the frontend shows the picker.

### Commands exposed to the frontend

| Module | Commands |
|---|---|
| `windows.rs` | `open_window`, `report_route`, `window_ready`, `hide_quick`, `quit_app`, `close_choice`, `list_windows`, `list_datasets`, `create_dataset`, `rename_dataset`, `remove_dataset`, `window_dataset`, `assign_dataset`, `replace_layout`, `window_sidebar`, `set_sidebar_width` |
| `backup.rs` | `export_zip`, `read_backup`, `extract_attachments`, `restore_backup_vault`, `folder_exists` |
| `attachments.rs` | `add_attachment`, `delete_attachment_file`, `delete_task_attachments`, `open_attachment`, `open_external`, `save_text_file` |
| `lib.rs` | `set_language` |
| `update.rs` | `update_check`, `update_install` |
| `vault/commands.rs` | `vault_status`, `vault_configure`, `vault_touch`, `vault_create`, `vault_unlock`, `vault_unlock_recovery`, `vault_lock`, `vault_change_password`, `vault_set_recovery`, `vault_list`, `vault_get`, `vault_save`, `vault_delete`, `vault_totp`, `vault_copy`, `vault_generate`, `vault_parse_otpauth`, `vault_open_url`, `vault_export_csv`, `vault_import_csv`, `vault_backup`, `vault_restore` |

`update.rs` asks the GitHub API for the latest release only on request; `update_install` uses `tauri-plugin-updater`, emits `update-progress` to every window, saves the open note, freezes `windows.json` (`prepare_exit`) and restarts. Frontend: `updates.svelte.ts`, `UpdateSettings.svelte`, `UpdateBanner.svelte`. Keys and releases: [UPDATES.md](UPDATES.md).

Window-creating commands are `async` and handlers go through `spawn_new_window` (a separate thread): creating windows from a synchronous command or the main thread can deadlock on Windows.

### Permissions

`src-tauri/capabilities/default.json` grants the default core permissions, SQL (`sql:default`, `sql:allow-execute`), autostart, dialog and `core:window:allow-set-title` to all windows. Add a permission there when you use a new plugin API from the frontend.

### Undo, search, reminders

- **History** (`store.svelte.ts`): `record()` pushes `{label, key, undo, redo}`; same-`key` entries within 1.5 s merge; `batch(label, fn, toast)` groups several operations into one entry; limit 100; `clearHistory()` on data-set change. Deleting keeps attachment files (list in `localStorage` `toodly-internal.pendingPurge`, purged after 6 h or on eviction). `onTasksRemoved(fn)` lets the UI drop selection of vanished tasks.
- **Search**: `SearchDialog.svelte`, opened with `ui.searchOpen`.
- **Reminders** (`reminders.svelte.ts`): on the desktop a 20 s tick per non-quick window; dedupe through `toodly-internal.reminded` (not backed up); only the data set open in a window is checked. **On Android** there is no tick notification: the reminders of *every* data set are handed to the system with `plugin:notification|batch` (the command that stores them, so the plugin's boot receiver restores them; `sendNotification` would not) and cancelled when the task changes. `remindplan.ts` (pure, tested) decides what to schedule, cancel or show at once; what the system holds is in `toodly-internal.scheduled`; at most 200 pending (Android allows 500 alarms). It runs on task changes, on `sync-applied`, every 20 s and when the app is hidden. Exact alarms need the manifest permissions written by `android:setup`. Uses `@tauri-apps/plugin-notification` (`tauri-plugin-notification` in `Cargo.toml`, registered in `lib.rs`, permission `notification:default`).
- **Migrations** (`schema.ts`): `addColumn()` is idempotent and `PRAGMA busy_timeout = 5000` is set, so concurrent windows can migrate the same file.
- `toodly-internal.*` localStorage keys are runtime state and are not part of backups (except the automatic backup frequency, folder and copies, see §6).

### Tags, recurrence, milestones (schema additions)

New `tasks` columns (guarded by `addColumn`): `tags` (lowercase words separated by spaces; `src/lib/tags.ts` normalizes/parses; `Task.tags` is a `string[]`, converted in `applyPatch` and on load), `recur_until` (ISO date) and `milestone` (0/1). `recurrence` is now a free string: `none | daily | weekly | monthly | yearly | weekdays | monthend | dow:1,4` (0 = Sunday); `nextOccurrence()` in `dates.ts` interprets it and `spawnNextOccurrence` shifts the other dates by the same day delta. `parseQuick(text, lists, withTags = true)` returns `tags` (bulk import passes `false`). The `tag:<name>` scope and the `tag` filter rule live in `views.ts`. `EXPORT_FORMAT_VERSION` is unchanged: backups copy the columns that both sides have.

GanttView extras: `critical` (tight dependency chain ending at the latest end date), `lateIds`/`lateKeep`, link-drag (`startLink`, `store.addDep`) and row virtualization (`win`/`visible`, active above 120 rows). Appearance prefs (`density`, `textScale`) are applied to `<html>` (`data-density`, CSS `zoom`) by `uiprefs.svelte.ts`.

GraphView: `graph.ts` is pure (no Svelte, store or DOM) and unit-tested (`tests/graph.test.ts`). `buildGraph()` takes the groups and the already-sorted tasks of the view and returns nodes (`group` / `task` / `add`), connectors and the size of the graph; layout is a stacked tree (root groups side by side, children below with a rounded elbow, sub-tasks indented) and positions are never stored: the manual `sort` only orders siblings. `depEdges()` / `depPath()` give the dependency curves. Colours: top-level groups take an index into `PALETTE` (20 entries, by creation order); each node carries `--gh` / `--gl` (`paletteStyle()`), and the CSS in `GraphView.svelte` turns them into `--gfill`, `--gborder`, `--gacc` with one set of tones for the light and one for the dark theme (`.dark .gx`). The canvas uses native scrolling (`data-scroll="xy"`, so `dnd.svelte.ts` auto-scroll and the global `scrollIntoView` keyboard navigation work) around a scaled "world" `div`; the minimap and the zoom pivot convert pointer coordinates with the ratio `getBoundingClientRect().width / offsetWidth` so they stay correct when the interface size setting uses CSS `zoom`. Cards are `[data-task][data-task-id]` so selection, keyboard navigation and the details panel need no special code. Zoom and scroll position are kept in a module-level map per data set and view (in memory only).

### Adding a command

1. Write the `#[tauri::command]` function (take `AppHandle` / `WebviewWindow` as needed; `window.label()` identifies the caller).
2. Register it in `tauri::generate_handler![…]` in `lib.rs`.
3. Call it with `invoke('name', { camelCaseArgs })` from the frontend (Tauri converts argument names to camelCase).
4. Return `Result<_, String>` with a **code**, not a sentence, for errors the user can see.

## 6. Backup format

A single `.zip`:

```
manifest.json                         { app, formatVersion, exportedAt, parts, workspaces, datasets, windows, prefs, autoBackup?, autostart? }
memos.json                            notes, if included
vault.db                              copy of the encrypted vault (VACUUM INTO), if included
workspaces/<setId>.json               dump of all tables of the set
attachments/<setId>/<attachmentId>/<name>
```

A backup is made of **parts** (`backupparts.ts`: `todo`, `vault`, `notes`, `app`); any of them can be missing. `formatVersionFor` picks the lowest version that loses nothing: **1** data sets only; **2** also `memos.json`; **3** when there is `vault.db` or no data sets, because an older version would accept such a file and "overwrite" would delete everything with nothing to restore. Import reads the manifest first and rejects files that are not from toodly, have no version, or are newer than supported (`UNSUPPORTED_VERSION:<n>`). A future format change should bump the version and add a dedicated reader (`read_backup` in `backup.rs`, `pickAndReadBackup` in `backup.ts`). Import modes: **append** (new sets, names disambiguated with " (2)", " (3)"…, ids regenerated where needed) and **overwrite** (wipe everything, restore sets, layout and prefs through `replace_layout`). With no data sets in the file, overwrite only replaces what is there (notes, layout, prefs) and deletes no set. The vault is restored by its own action, `restore_backup_vault`, with the rules of `vault_restore` (validated file; replacing needs the current vault unlocked). The vault copy is staged in the app data folder and removed right after.

`autoBackup` (`{ mode, dir, keep }`, with the `app` part) is restored by overwrite; a `dir` that does not exist (`folder_exists`) is not applied and is kept in `toodly-internal.autoBackupMissingDir` for the warning in the Backup window.

`autostart` is read from and applied to the OS registration. Preferences with a file copy that wins at startup (`sync-every`, `vault-view`, `vault_visible.txt`) are rewritten by `restorePrefs`. **A new setting kept outside `localStorage` `toodly.*` must be added to the manifest and to `restorePrefs`.** Left out on purpose: `sync.json` (device name, keys, pairings, server and vault switches) and the runtime `toodly-internal.*` keys.

The selection (`toodly.backupOff`, the parts left out) is a preference and is used by *Back up the selected items now* and by the automatic backup. *Export all…* in the Data window is fixed to `todo`, `notes`, `app`.

## 7. Conventions

- Svelte 5 runes (`$state`, `$derived`, `$effect`); no legacy stores.
- Keep SQL in `store.svelte.ts` (or `backup.ts` / `workspace.ts` for whole-set operations). Components call store methods.
- Use stable ids, never array indices, to reference sets, windows, tasks, lists, groups.
- No hardcoded user text (see Internationalization); Rust returns codes.
- Keep documentation updated: README, FEATURES, USER_GUIDE and this file when behavior changes, including per-OS build notes.
- Version bumps touch `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` together; the About dialog reads the version from `package.json` at build time (`__APP_VERSION__` in `vite.config.ts`).

### Templates, backups, previews, .ics

- `templates.svelte.ts`: templates in `localStorage` (`toodly.templates`), nodes keep date offsets from the root task; `useTemplate` creates tasks inside `store.batch` (one undo step).
- `autobackup.svelte.ts`: scheduler (20 s after start, then every 30 min) using `autoBackupTo()` in `backup.ts` with the parts of `backupSelection()` and the Rust command `prune_backups(dir, keep)` (deletes the oldest `toodly-auto-*.zip`). State in `toodly-internal.autoBackup*`; cross-window lock key `toodly-internal.autoBackupLock`.
- `read_attachment` (Rust, `attachments.rs`) returns the bytes of an attachment (inside the attachments root, max 8 MB) as `tauri::ipc::Response`; `AttachmentPreview.svelte` builds a Blob URL.
- `ics.ts` is pure (no Tauri) and unit-tested; `exportics.ts` handles the save dialog.
- Tests live in `tests/` and mock `src/lib/i18n.svelte` with `vi.mock`; `vitest.config.ts` is separate from `vite.config.ts` so no SvelteKit plugin is needed.

### Development plans

Open work lives in one file, [plans/TODO.md](plans/TODO.md): when an item ships, what is lasting moves into the permanent docs (FEATURES, USER_GUIDE, DEVELOPER, MANUAL_TESTS, CHANGELOG) and the item is removed. [ROADMAP.md](ROADMAP.md) only gives the general direction; known limitations are in §12.

### Changelog and releases

`CHANGELOG.md` (Keep a Changelog format) is the single source of release notes. While working, add items under `## [Unreleased]`. To release: rename it to `## [x.y.z] - YYYY-MM-DD` (and open a fresh *Unreleased*), bump the version in `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` (and the lockfiles), commit, then `git tag vx.y.z && git push --tags`. The workflow checks the tag against `package.json` and the changelog, runs `npm test`, builds the installers and creates the GitHub release with the changelog section as its text (`node scripts/release-notes.mjs x.y.z` prints it locally).

## 8. Useful checks

```bash
npm run check                 # svelte-check / TypeScript
npm test                      # vitest: logic tests in tests/ (dates, quick-add parsing, tags, scopes/filters, .ics)
cd src-tauri && cargo check   # Rust type-check
npm run tauri dev             # run the app with hot reload
```

Known limitations are in §12.

## 9. Password vault

Design, cryptography and threat model: see *Design, cryptography and threat model* at the end of this section. Code map:

| File | Role |
|---|---|
| `src-tauri/src/vault/crypto.rs` | Argon2id (KEK), XChaCha20-Poly1305, HKDF, key wrapping, recovery key |
| `store.rs` | `rusqlite` store (`vault_meta`, `vault_items`; soft delete = tombstone), `backup_to` (`VACUUM INTO`) |
| `model.rs` | payload (`entry` / `group`), `ItemHeader` (list view without secrets) |
| `mod.rs` | `Vault` service: create / unlock / lock, items, history, TOTP |
| `audit.rs` | password check: weak, reused, site name inside, same pattern, unchanged since before `old_before`. The command `vault_audit` returns ids and flags only. UI logic in `src/lib/vaultview.ts` / `vaultprefs.svelte.ts` |
| `policy.rs` | master-password policy (12 characters and not common; otherwise only with `allow_weak`), file name (`vault.db`); embedded lists in `words/` (see its README) |
| `totp.rs`, `generator.rs`, `util.rs` | RFC 6238 TOTP, password and passphrase generator, helpers |
| `csvio.rs` | CSV import (header mapping) / export, `verify_password`, backup validation |
| `commands.rs` | Tauri layer: `VaultState` mutex, idle watcher (5 s poll) emitting `vault-locked`, clipboard with auto-clear, all commands (`#[tauri::command(async)]` because Argon2 takes ~0.2 s) |
| `src/lib/vault.ts` | typed `invoke` wrappers, error-code mapping, small helpers (strength, expiry, safe URL) |
| `src-tauri/src/sync/vault.rs` | vault sync: wire types, `collect` / `apply` of encrypted rows (see §10) |
| `src/lib/vault.svelte.ts` | UI state (status, headers, password-check findings), `vault-locked` and `vault-synced` listeners, activity pings (`vault_touch`), config push, phone: lock after 30 s in the background, `vaultNav` for the back button |
| `src/lib/components/Vault*.svelte` | `VaultView` (lock screen, tree, list, drawer), `VaultEntryEditor`, `VaultGroupEditor`, `VaultSecurity`, `VaultTransfer` |

Rules to keep when changing it:
- Keys and decrypted data live only in Rust. `vault_list` returns headers only; `vault_get` returns one entry on demand. Notes and every field are rendered as plain text, never through `{@html}` or the Markdown renderer.
- Errors are string codes (`WRONG_PASSWORD`, `VAULT_LOCKED`, `WEAK_PASSWORD:<n>`, `COMMON_PASSWORD`, `INVALID:<msg>`…) mapped to translations in `vaultErrorKey`.
- Navigation: the vault is `scope=vault` (shown by `+page.svelte` when `uiprefs.showVault`); the Header hides the view switcher there. Settings keys: `toodly.showVault`, `toodly.vaultIdle`, `toodly.vaultClip` (per device, sent to Rust with `vault_configure`); list state in `toodly.vaultClosed`, `toodly.vaultSort`, `toodly.vaultIgnored`, `toodly.vaultOldAfter` (ids only, never secrets).
- The app has a strict **CSP** (`tauri.conf.json`: `csp` and `devCsp`). A new external resource or inline script needs an explicit source there.
- A master password shorter than 12 characters is refused with `WEAK_PASSWORD:12`, a common one (`policy::is_common`) with `COMMON_PASSWORD`, unless the command is called with `allowWeak: true`; the UI shows a confirmation first. There is no debug/release difference, so no release checklist is needed for it.
- Phone: `VaultView` has a compact layout (`isMobile`): icon toolbar, the detail is a full-screen sheet, the screen is protected with `setSecureScreen` while the view is mounted, TOTP can be scanned with the camera, import/export is desktop-only. Android hardening (`FLAG_SECURE` bridge `ToodlySecure`, `allowBackup=false`, icons) is applied to the generated project by `npm run android:setup` — rerun it after every `tauri android init`.
- Tests: `cd src-tauri && cargo test --lib vault` (also `--release`); `npm test` covers the TypeScript helpers (`tests/vault.test.ts`, `tests/vaultview.test.ts`).

### Design, cryptography and threat model

**Goals.** A dedicated area of toodly for logins (group, title, username, password, URL, notes, TOTP, icon, dates, expiry), opened with a master password, everything sensitive encrypted at rest, the same data on PC and phone through the LAN sync **without the sync engine ever needing the master password**. Non-goals: an Android autofill service or browser extension (copy/paste only), passkeys, sharing between users, cloud sync, favicon download (it would leak which sites you use), attachments in entries.
*Honest note:* a home-made password manager is higher-stakes than a to-do list. Only audited RustCrypto primitives are used (no home-made cryptography), but the design has **not been reviewed by anyone**; keep the CSV export so you can always leave, and do not move critical accounts into it until you trust it.

**Not a data set.** The vault is a separate store: its own file `vault.db`, opened **only by Rust** (`rusqlite`, not `tauri-plugin-sql`), never listed among the data sets, in a backup zip only as its encrypted file, with its own lock state and master password. One vault per installation (the format carries a `vault_id`, so several would need no format change). It is a separate area (`scope=vault`), not a view mode.

**Data model.** `vault_meta` (one row: `vault_id`, `format`, `kdf` JSON `{alg:"argon2id", m_kib, t, p, salt}`, `wrapped_key` + nonce, optional recovery wrap, `meta_version`, `updated_at`; the `dev` column is a legacy always-0 flag) and `vault_items` (`id`, `created_at`, `updated_at`, `deleted`, `fmt`, `nonce` 24 bytes, `ct`). Plaintext in the file: ids, timestamps, the deleted flag, sizes, KDF parameters; everything else is in the encrypted JSON payload — `kind` (`entry` / `group`), group parent, title, username, password, URL, notes (plain text, never rendered as markdown/HTML), `totp {secret_b32, algo, digits, period, issuer}`, `icon {name, color}`, expiry, `favorite`, and `history` (last N previous passwords with dates, managed only by the vault). Group names are encrypted too. Deleting sets `deleted = 1`, empties `ct` and bumps `updated_at`: that row is the tombstone and syncs like any other (no triggers on these tables).

**Cryptography.**
1. `KEK = Argon2id(master password, salt, m = 64 MiB, t = 3, p = 1)`; the parameters live in `vault_meta.kdf` so every device derives the same key (to be re-measured on the real phone). `VK` = random 32-byte vault key, stored only wrapped (`XChaCha20-Poly1305(KEK, VK)`); `enc_key = HKDF-SHA256(VK, "toodly-vault/items/v1")`, the raw VK is never used directly.
2. Each item: `XChaCha20-Poly1305(enc_key, random 24-byte nonce, payload, AAD = vault_id | item_id | fmt)` — a ciphertext is bound to its row and vault, so swapping or replaying blobs fails to decrypt. Fresh nonce at every write.
3. Changing the master password: new salt, new KEK, re-wrap the **same** VK (items are not re-encrypted), `meta_version`++; other devices ask for the new password at their next unlock.
4. Recovery key: random 256-bit key shown once (Base32), wraps a second copy of VK. Without master password or recovery key the data cannot be recovered, by design.
5. Keys and decrypted payloads live only in Rust memory while unlocked, in `zeroize`d buffers; nothing in `localStorage`, window titles, notifications or logs; the clipboard is handled in Rust (`vault_copy`), auto-cleared only if it still holds that value; TOTP is computed locally (RFC 6238, tested with the RFC vectors); the generator uses the OS CSPRNG.

**WebView hardening.** Strict CSP in `tauri.conf.json`; vault fields are never rendered with `{@html}` (the app uses it for task markdown, sanitised with DOMPurify, nowhere else); no DevTools in release builds. Android: `FLAG_SECURE` on the vault screen, `allowBackup=false`, background lock after 30 s.

**Threat model.** Protected against: someone copying `vault.db` or a backup; a stolen or lost phone/PC while the vault is locked; sniffing or tampering on the LAN; another LAN device without the pairing secret; swapping or replaying ciphertext between rows. Not protected against: malware or a keylogger on an unlocked device; a weak master password (Argon2id slows offline guessing, it does not prevent it); someone watching the screen; a compromised WebView if the CSP/`{@html}` rules are not kept; losing both master password and recovery key. A lost phone holds an encrypted copy protected only by the master password: a long one matters.

**Decisions** (2026-11-28): the vault may sync (opt-in on both devices) and the phone can add and edit entries; the recovery key is shown at creation and skippable only after an explicit confirmation; auto-lock 5 min idle on the PC (configurable), 30 s in the background on Android; the master password is typed on every device and never leaves it, V1 has no persistent quick unlock; a master password under 12 characters needs an explicit confirmation in every build (no weak/dev mode); CSV import from Bitwarden, Chrome/Edge/Firefox and KeePass/KeePassXC, plaintext CSV export only after re-entering the master password; the vault backup is a copy of the already-encrypted file (a backup under a separate passphrase was postponed). Rejected: autofill into other apps, per-field merge (it would need the key during sync), a short PIN (offline brute-force unless attempts are limited by hardware).

## 10. Mobile shell and sync

*What is still open is in [plans/TODO.md](plans/TODO.md).*

### Decisions (taken 2026-11-28)
- Phone = **companion**: browse, tick, quick-add and edit the basic fields; rows travel whole, so fields the phone does not show are never lost. Mobile views: List, Kanban, Calendar (+ Today as a smart list). Minimum Android 8.0 (API 26).
- Roles: **PC = server, phone = client** (the phone syncs only when the PC is on and reachable). Scope: **all data sets**. Conflicts: **last-writer-wins per row**. Not synced: attachments, the `toodly.*` per-device preferences (language, theme, current view…), the vault. Pairing: **pinned self-signed certificate** + one-time code (QR); HMAC over plain HTTP was discarded because Android blocks cleartext traffic.

### Mobile
- `src/lib/platform.ts` exports `isMobile` (Android/iOS user agent, or `?mobile=1` / `toodly.forceMobile`). `+layout.svelte` renders `MobileShell.svelte` instead of the sidebar + header layout: drawer sidebar, top bar, bottom navigation (List / Kanban / Calendar), the task panel full screen, a per-view toolbar (Kanban grouping, calendar range). Components hide desktop-only things with `isMobile` or the Tailwind `max-sm:` variant. The Android back button (`onBackButtonPress`) closes dialogs/menus, then the drawer, then the task panel, then returns to the List and finally exits.
- Rust: `#[cfg(desktop)]` / `#[cfg(mobile)]` (set by `tauri-build`). On mobile there is one window, `main` (`windows.rs`); tray, menu, shortcuts, autostart and single-instance exist only on desktop (their crates are in a `cfg(not(android/ios))` dependency table). Capabilities: `default.json` (desktop) and `mobile.json`; `tauri.android.conf.json` / `tauri.ios.conf.json` give each platform its identifier and window. The barcode-scanner plugin (camera, for the pairing QR) is mobile-only.
- Every new view or setting must say whether it is shown on mobile.

### Sync (`src-tauri/src/sync/`)
- `engine.rs` — the merge, independent of Tauri and tested on temporary SQLite. *State-based*: every synced table has `updated_at` (ISO UTC, ms), stamped by triggers on insert/update unless the writer set it; deletes leave a row in `_tombstones`. `ensure` installs columns, `_sync_meta`, `_tombstones` and triggers; `collect(since)` returns everything newer than a cursor; `apply(changes)` merges in one transaction (the `applying` flag silences the triggers, foreign keys are deferred, dangling references are cleared instead of failing). Rules: newer `updated_at` wins; a tie is broken on the row content so both sides converge; an edit after a delete resurrects the row, a delete after an edit wins; unknown columns travel and are kept. Synced tables: `lists, task_groups, tasks, notes, filters, task_deps` (`TABLES` — add a table there when the schema gains one; a new column needs nothing). Tombstones older than 90 days are dropped after a successful sync (a device away for longer must be paired again). The triggers live in the database, so they also capture the frontend's writes (tauri-plugin-sql); the schema is still owned by `src/lib/schema.ts`.
- `net.rs` — no HTTP, no async runtime: a length-prefixed JSON frame over TLS 1.3 (`rustls`), one thread per connection. The PC generates a self-signed certificate once; clients pin its SHA-256 fingerprint (taken from the pairing code).
- `service.rs` — persistent config (`sync.json` in the app data dir: device id, certificate, paired peers/remotes, cursors), pairing, the protocol (`hello`, `pair`, `stores`, `schema`, `sync`) and the client loop; it reaches the databases through the `Stores` trait (a temp-dir implementation in the tests, the app's data sets in `commands.rs`).
  - *Pairing*: 128-bit one-time code, valid 5 minutes, five wrong tries cancel it; the result is a per-device token stored hashed on the PC. The pairing text is `toodly1:` + base64url JSON (addresses, port, fingerprint, code); the PC shows it as a QR (rendered in Rust, `qrcode` crate) and the phone scans it with the camera or accepts it pasted.
  - *Sync round*: `hello` measures the clock offset (half a round trip; under 2 s ignored) and the client shifts its timestamps by it; the data-set lists are exchanged (a set that exists on one side only is created on the other, with its schema copied from the peer; the client does not offer a *pristine* set — no tasks, notes, filters, groups or deletions, at most one list — such as the one the phone creates at first launch; deleting a set is **not** propagated); per set the client sends what is newer than its push cursor and receives what is newer than its pull cursor. Cursors overlap by 5 s (the merge is idempotent, so re-reading is harmless).
  - *Clock that moves backwards* (hybrid logical clock): every database keeps the last stamp issued or seen (`_sync_meta.hlc`). The triggers stamp each write with `max(app stamp or now, hlc + 1 ms)` and store it as the new `hlc`, so stamps never decrease; received stamps raise `hlc` (capped at now + 1 day, so a wrong clock elsewhere cannot drag everyone forward); each sync round raises `hlc` to the cursor time, so edits made after a backward jump are stamped above the cursor and are pushed next round. Sync uses an *effective* clock `max(wall clock, hlc)` for the offset measurement (`hello` also answers with the server's), the cursors and `clock_ms`. Side effect: with a clock set back for a long time, stamps stay at the pre-jump time until the wall clock catches up (they are just slightly older than real time). Test hook: `_sync_meta.clock_shift_ms` shifts the database's `now` (used only by tests).
  - *Three or more devices* (one PC server, several phones): besides the edit stamp, `apply_at` records in `_received(tbl,row_id,at)` *when the server received* each row or deletion (server clock, same domain as the cursors; pruned with the tombstones after 90 days). The server answers `sync` with `collect_for_pull`: rows with `updated_at > since` **or** received after `since`. So a row edited offline on phone B that reaches the PC late, with a stamp older than phone A's cursor, is still forwarded to A. Clients use plain `collect`/`apply` (they only talk to one server). Not covered: a phone relaying between two *servers* (rows received from one would be pushed back as new).
- `vault.rs` — **vault sync** (opt-in `vault_sync` in `sync.json`, must be on at both ends; otherwise the op answers `remote_off`). Only ciphertext moves: the rows of `vault_items` (soft-deleted rows are the tombstones) and the `vault_meta` row, so the master password is not needed and a locked PC can sync. One op `vault` in the same TLS channel: the client sends its meta and the items newer than its push cursor (`__vault` in the remote's cursors); the server merges and answers with its meta and the items newer than the pull cursor. Rules: item with the later `updated_at` wins (ties: deleted, then bytes); meta with the higher `meta_version` wins (then `updated_at`), so a password change on one side reaches the other, whose next unlock needs the new password; different `vault_id` → state `conflict`, nothing is touched (the UI offers `vault_discard` to drop this device's vault and adopt the other); a device without a vault adopts the other's and ignores cursors; a newer `format` is refused. *Overwritten-version safety net*: `apply_since(…, baseline)` — `baseline` is the last exchange with that peer (the client's push cursor, or the `since` the server was given) — when an incoming row replaces a local, non-deleted row with different ciphertext **and** the local row was edited after `baseline` (a concurrent edit), the local ciphertext is copied to `vault_overwritten` (`seq`, `item_id`, `archived_at`, row bytes) in `vault.db`, still encrypted. `Vault::list_overwritten` (decrypts titles, drops entries older than 30 days), `restore_overwritten` (creates a **new** entry from it, never touches the current one) and `discard_overwritten`; commands `vault_overwritten_list|restore|discard`; UI in *Vault security*. Plain updates (no local edit since the last exchange) are not archived; `vault_discard` clears the table. After applying, `after_sync` (vault/commands.rs) drops the in-memory vault if the meta changed (forcing a new unlock) and emits `vault-synced`. 7 unit tests + 3 service tests.
- `news.rs` — **unseen news**: `engine::apply_at` and `vault::apply_since` return `touched` (kind, id, new/changed/deleted); the service passes it to `Stores::arrived`, except on the first exchange with a device (request field `first`; older clients: empty cursor). The list is kept in `news.json` (ids only, never titles, never synced). `engine::news_of` maps a table row to the item it belongs to (a task comment → its task) and `NOT_NEWS` lists the columns that do not count (`sort`…). **To add a kind**: a constant in `news.rs`, `touch` it where the merge happens (`news_of` or a store like `memos/`), an entry in `KINDS` (`newslogic.ts`) and a section in `NewsDialog.svelte`. Commands `news_list`, `news_seen`, `news_clear`; event `news-changed` (payload: items just arrived, empty when something was seen). UI: `news.svelte.ts` (each window: list, message, seen on open), `badge.svelte.ts` (taskbar overlay), `badgeicon.ts` (drawing). The hidden Quick Add window owns the tray icon and the system notification, because it is one and always exists. Android: the `ToodlyNews` bridge written by `scripts/android-setup.mjs` posts one silent notification with `setNumber`; the notification plugin has the field but does not apply it.
- `discovery.rs` — **finding the PC again** (mDNS, `mdns-sd` crate, pure Rust): while the server is on it advertises `_toodly._tcp` with TXT `id=<device id>` (no host or user name). When none of a remote's stored addresses answers, `ping` / `sync_now` browse for 3 s, try the announced address with the **pinned certificate**, and only then store it (new first, at most 4) with the new port. On Android a multicast lock is held around those calls (`ToodlyLocalNet.multicast`). Not on iOS yet (needs the Bonjour entitlement). Real-network test: `cargo test --lib -- --ignored discovery`.
- `commands.rs` — Tauri commands (`sync_status`, `sync_set_server`, `sync_pairing_start`, `sync_pair`, `sync_now`, `sync_ping`, `sync_set_vault`, `sync_forget_*`, `sync_prepare`) and the `sync-applied` / `sync-peer` events; default device name (*PC* + host name, *Phone* + Android model) and upgrade of the names older versions assigned.
- Frontend: `src/lib/sync.svelte.ts` (API, status, automatic sync on the phone at start, when the app returns to the foreground — at most every 30 s — and every N minutes while visible (`toodly.syncEvery`, default 5), reload on `sync-applied`, per-remote link state from `sync_ping`) and `SyncSettings.svelte` (Settings → Sync). `syncstatus.ts` (pure, tested) decides when the phone leaves its empty first-run set for the one received from the PC. The server records `last_seen` per peer; there is no standing connection, so status means *last contact*. `+layout.svelte` calls `sync_prepare` whenever a data set is opened.
- Tests: `cargo test --lib sync` (64 tests, including two devices syncing over a loopback TLS connection). Adding a column to a synced table needs no sync change (rows travel whole); adding a table does.

## 11. Notes

Internal name **memos** (the table `notes` already holds task comments). Global, not per data set.

- **Rust** (`src-tauri/src/memos/`): `mod.rs` owns `memos.db` (app config dir) and every rule; `commands.rs` exposes `memos_list|memo_get|memo_save|memo_trash|memo_restore|memo_purge|memo_resolve|memos_dump|memos_load|memos_wipe|memo_editing` and emits `memos-changed`. The frontend never opens this database.
- **Autosave**: 0.7 s after the last change, on closing the note and when the page is hidden. On the desktop a window with a note open (`memo_editing`) is hidden first and destroyed 0.6 s later, and *Quit* waits the same, after emitting `memo-flush` (`memos/commands.rs::save_then`).
- **Body**: JSON `{blocks:[{t:'md',md} | {t:'draw',w,h,s:[{c,w,h?,p:[x,y,pressure,…]}]}]}` (logical units; the sheet uses the whole window width; `w` is how far right the strokes reach (at least 320), and a drawing is scaled down, never up, when the screen is narrower than `w`). `text` (search) and `preview` (thumbnail) are computed by the frontend on save (`src/lib/memodoc.ts`, pure and tested).
- **UI**: `src/lib/components/notes/` — `NotesView` (list), `NoteModal` (the open note, autosave), `TextBlock` (Tiptap with `@tiptap/markdown`), `DrawBlock` (canvas, pointer events, palm rejection). `memos.svelte.ts` holds the window state.
- **Sync** (`sync/memos.rs`, op `memos`): no cursors and no clocks. Every version has an id (`ver`) and remembers the ids it descends from (`hist`; a version enters it only if it was sent to someone, so autosave does not fill it). The client sends its `{id, ver}` index; the server answers with the notes that differ and its own index; the client merges and pushes back what the server lacks. A descendant replaces its ancestor; same content merges silently; live beats deleted; otherwise it is a **conflict**: each side keeps its row and stores the other in `conflict` (one at most). `resolve` creates a version descending from both. An old peer answers *unknown operation* and nothing is lost. `memo_save` takes `base`: if a sync changed the row while the user was typing, that becomes a conflict instead of being overwritten.
- **Trash**: `deleted_at`; after 30 days the content is emptied (`purged`), after 90 the row is removed (`gc`, run when the list is read and at each sync).
- **Android share**: `scripts/android-setup.mjs` adds the `SEND` intent filter and the `ToodlyShare` bridge; `src/lib/share.ts` turns it into a note.
- **Tests**: `cargo test --lib memos`, `cargo test --lib sync`, `tests/memodoc.test.ts`, `tests/share.test.ts`.

## 12. Known limitations

### General
- **List virtualization**: only the Gantt renders rows around the visible area; the List does not (drag & drop and variable row heights make it risky to change without being able to try it).
- **Kanban by tag**: tags show on the cards, but there is no column-per-tag grouping.
- **English translations**: every key exists, but they have not been reviewed by a native speaker.
- **Reminders** on the desktop are checked only for data sets open in a window (also the one hidden in the tray), and only while toodly is running. On Android they are scheduled in the system, but a task changed on the PC is rescheduled only after the phone has synced.
- **Automatic backup** runs only while the app is running; its settings are per computer (a backup carries them only with *App data*).
- Creating a dependency by dragging in the Gantt cannot be undone with `Ctrl+Z`.
- *Last day of the month* recurrence: the first occurrence is the due date you set; from the next one on it is the end of the month.
- **Automated tests**: on the TypeScript side they cover pure logic only (dates, quick-add, tags, views/filters, `.ics`, Graph layout…), with none for the data-set database, migrations, import/export, the store or the components; the Rust tests cover the vault and the sync.
- On Linux/Wayland global shortcuts may be unavailable.

### Graph view
- No node virtualization: every node is in the DOM, so very large graphs (hundreds of tasks) may be slow.
- The background is a dot grid (no starry sky); zoom and position are remembered only while the app is open, not across restarts.
- The open/closed state of the *No group* node is not saved (real groups share their state with the List and the Gantt).
- Sub-tasks whose parent is not in the current view appear under *No group*, as in the List.
- Dependencies cannot be created from the Graph (use the details panel or the Gantt).
- The plain mouse wheel scrolls the canvas; zoom is `Ctrl` + wheel (or the slider).
- The layout is a single column per level; groups with a very large number of direct children make a tall column.

### Sync
- A phone relaying between two *servers* (two PCs) would push back rows it just received (the late-row fix assumes one PC server; see §10).
