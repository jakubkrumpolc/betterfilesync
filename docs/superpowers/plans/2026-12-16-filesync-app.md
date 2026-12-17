# FileSync App Implementation Plan (plan 2 of 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the FileSync desktop app: a Tauri 2 window with a React interface over the finished `filesync-engine`. It has the Start, Compare, file list, Syncing and Done screens, plus Recent, Settings, the Windows 11 look, and an installer.

**Architecture:**
- **Engine** (`crates/engine`): no interface code. Two small engine tasks come first:
  - folder identity checks before and during a sync;
  - a few additions the app needs.
- **App crate** (`crates/app`, `filesync-app`): owns the compare/sync session.
  - `Compared` and `Plan` stay in Rust. Only the view types in `views.rs` cross the IPC boundary.
  - TypeScript bindings for those types are generated with `ts-rs`.
  - All app logic lives in plain modules, tested with `cargo test` without a Tauri runtime. `commands.rs` holds one-line Tauri wrappers.
- **Interface** (`ui/`): React + Vite.
  - Every backend call goes through one `Api` interface. That makes the screens testable with a fake `Api`.
  - A `?demo=<screen>` mode runs the real screens on fixture data, so they can be screenshotted against the mockups in headless Edge.

**Tech Stack:**
- **Rust:**
  - Stable 1.100, edition 2024.
  - `tauri` **2.x**. Not 3.0: it is alpha, and this plan uses Tauri 2's APIs.
  - Plugins: `tauri-plugin-dialog`, `tauri-plugin-opener` and `tauri-plugin-notification`, all 2.x.
  - Other crates: `ts-rs` 12, `serde_json`, `windows` 0.101 (Windows only).
- **Interface:**
  - Node 26 and npm 11 are installed.
  - Packages: `react` 19, `vite` 8, `@vitejs/plugin-react`, `typescript`.
  - Tauri packages: `@tauri-apps/api`, `@tauri-apps/plugin-dialog` and `@tauri-apps/plugin-notification`, all 2.x.
  - Other: `@tanstack/react-virtual`.
- **Interface tests:** `vitest`, `jsdom`, `@testing-library/react`, `@testing-library/user-event` and `@testing-library/jest-dom`.
- **Tauri CLI:** `@tauri-apps/cli` 2.x.

**Spec:** `docs/superpowers/specs/2026-12-15-filesync-design.md` (approved). The sections this plan implements are 5, 7, 8.1, 8.3 and 8.4. The engine's behaviour (section 6) is already built.

**Read with this plan:**
- `docs/superpowers/notes/2026-12-engine-decisions.md` holds the engine rulings, and the "Parked for plan 2" list this plan picks up.
- The mockups in `docs/superpowers/specs/mockups/` set the look. The light-mode CSS values come from their `<style>` blocks:
  - `main-screen-options.html`: option A, the `.a-*` classes.
  - `compare-and-progress.html`.

## Global Constraints

- **Engine safety rules are unchanged.** Plan 1's Global Constraints still hold for the engine, including:
  - the restore folder;
  - the 2-second rule;
  - the guard rails (1,000 files or 25%);
  - the excludes;
  - the 60-second wake timeout.
- **Platform:**
  - Windows 11 is the main target.
  - Windows 10 22H2 must work, with a plain background instead of Mica.
- **Windows-only code** lives only in:
  - `crates/engine/src/platform/`;
  - `crates/app/src/look.rs`, the "small Windows-styling module" of spec 8.4;
  - `crates/app/src/drives.rs`'s call of `platform::drive_mask`.

  The interface has no Windows-only code. The only Windows-specific wording is what the spec requires ("File Explorer"), and it lives in `ui/lib/text.ts`.
- **IPC types:**
  - `Compared`, `Plan`, `Selection` and `Meta` never cross the IPC boundary. Only types from `crates/app/src/views.rs` do, plus these engine unit enums, given TS bindings by the engine feature `ts`: `Side`, `Mode`, `Kind`, `Category`, `Resolution`, `DeviceKind`, `ProblemKind`.
  - Times cross as Unix **milliseconds** (`i64`).
  - Every view type uses `#[serde(rename_all = "camelCase")]`. Enums with data use `#[serde(tag = "type")]`.
- **Bindings:**
  - `cargo test -p filesync-app` writes the TypeScript bindings to `ui/bindings/`. They are committed and never edited by hand.
  - After changing a view type, run that test and commit the regenerated files.
  - `grep -r bigint ui/bindings` must print nothing.
- **Never touch a network share in the background.** A network folder is checked only:
  - when it is chosen;
  - when a Recent entry is loaded;
  - when the window regains focus;
  - on "Check again";
  - by Compare and by Sync.
- **Local drives** are re-checked when the drive-letter mask changes. The mask is polled every 1 s with `GetLogicalDrives`, which is local only (ruling A1 below).
- **No long work on the main thread.**
  - Inspecting a folder, comparing and syncing run in `tauri::async_runtime::spawn_blocking`.
  - Progress reaches the interface at most every **100 ms** per stream. State changes are the exception: pause, lost connection, finish.
- **Copy:**
  - English, sentence case, plain verbs.
  - An action keeps the same name everywhere: "Sync" → "Syncing" → "Done".
  - **The exact strings in this plan's tests are binding.**
  - Paths shown to the user use `\` separators.
- **Look:**
  - The mockups are the reference.
  - Fonts: `"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif` for text, and `"Segoe UI Variable Display", …` for headings and numbers.
  - Body text is 14px/20px.
  - Radius: 4px for controls, 8px for cards.
  - Light and dark mode follow Windows. The accent comes from Windows.
- **Native feel:**
  - no browser context menu;
  - interface text is not selectable, but paths are (`user-select: text`);
  - `overscroll-behavior: none`;
  - a visible `:focus-visible` ring and full keyboard use;
  - `prefers-reduced-motion` turns off transitions;
  - browser shortcuts are blocked (reload, find, print, zoom, view source);
  - the window stays hidden until the first paint.
- **Data folder:** `FILESYNC_DATA_DIR`, else `%LOCALAPPDATA%\FileSync`, the same as the CLI. The engine keeps `pairs/` and `logs/` there. The app adds `recent.json` and `settings.json`.
- **Before every commit:**
  - `cargo fmt --all`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test -p <crate you changed>`
  - and for interface changes: `npm run typecheck` and `npm test`.
- **If `cargo build -p filesync-app` reports a missing `dist` folder**, run `npm run build` once.
- **No new runtime dependency** beyond those named here without a ruling in your report.
- **Commit messages** end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

**Rulings already made for this plan** (each with its cost if wrong):

- **A1. Drive changes are detected by polling `GetLogicalDrives` every second**, not by a `WM_DEVICECHANGE` window hook. The call is local, cheap and never touches a share. *Cost: up to 1 s of delay.*
- **A2. The native title bar is kept**, with the Mica backdrop on Windows 11, instead of a custom-drawn title bar. That gives the standard caption buttons and snap layouts. *Cost: the title bar shows "FileSync" with the app icon. Mockup A shows only the icon.*
- **A3. Free space is read once per compare** and reused for every review update. `Engine::sync` checks the guard rails again with fresh numbers. *Cost: the bottom bar's free space can be minutes old.*
- **A4. Leaving a folder out is saved to Recent as soon as it is unticked**, not only when Sync starts. *Cost: one small file write per click.*
- **A5. A dropped file is refused** ("Drop a folder, not a file."), and the panel keeps its folder. *Cost: the user has to drop the folder itself.*

## Review Focus

1. **The folder disappears or changes between Compare and Sync.** Examples: the SSD is unplugged, the NAS falls asleep, or another drive takes the letter.
   - Expected: Sync first waits for the folder (cancellable, showing "Connecting to …").
   - If the folder is still gone, Sync reports it in plain words.
   - Sync never runs the plan on a different drive.
   - Tests: Task 1 `sync_reports_a_deleted_folder_as_gone`; Task 8 `sync_reports_folder_gone`; Task 14 `folder gone returns to compare with message`.
2. **Pause, swap the SSD for another with the same drive letter, then resume.**
   - Expected: the run waits as if the connection were lost, and nothing is written to the other drive.
   - Tests: Task 1 `resume_rechecks_both_folders` and `connection_back_rechecks_the_other_folder`.
3. **Huge folders (100,000 to 1,000,000 items).**
   - Expected: the window never freezes.
   - Progress is throttled. The file list is virtualized and fetched by page. Times survive the trip to JavaScript.
   - Tests: Task 4 `meta_times_become_milliseconds`; Task 8 `bytes_events_are_throttled`; Task 16 `only visible pages are fetched`.
4. **A Recent pair whose SSD now has a different drive letter, or is unplugged.**
   - Expected: a different letter fills in the drive's current path. An unplugged drive shows "Samsung T7 isn't connected." and Compare stays disabled.
   - Tests: Task 5 `recent_locates_by_identity`; Task 12 `recent entry for an unplugged drive shows not connected`.
5. **Inputs the interface should never send, but might.**
   - Examples: a `..` path; resolving a file/folder conflict; opting in an item that wasn't deleted; ticking a child under a left-out folder; a corrupt `recent.json` or `settings.json`.
   - Expected: each is refused with `NotApplicable`/`BadPath`, or disabled in the interface. A corrupt file starts empty.
   - Tests:
     - Task 5 `corrupt_files_start_empty`;
     - Task 7 `rejects_unsafe_paths` and `kind_mismatch_conflict_cannot_be_resolved`;
     - Task 15 `children of a left-out folder are disabled`.

---

## File Structure

```
package.json                    npm scripts + interface deps + @tauri-apps/cli
tsconfig.json                   strict, jsx react-jsx, moduleResolution bundler, include ["ui"]
vite.config.ts                  root ".", port 1420 strictPort, outDir dist; vitest (jsdom)
index.html                      <div id="root">, /ui/main.tsx
.cargo/config.toml              [env] TS_RS_EXPORT_DIR, TS_RS_LARGE_INT
.gitignore                      + node_modules, dist, shots
scripts/shot.ps1                headless-Edge screenshot of a demo screen
crates/engine/...               Tasks 1-2 only
crates/app/Cargo.toml           package filesync-app (lib filesync_app, bin filesync-app)
crates/app/build.rs             tauri_build::build()
crates/app/tauri.conf.json      window, bundle (NSIS)
crates/app/capabilities/default.json
crates/app/icons/               source.svg + files made by `npx tauri icon`
crates/app/src/main.rs          windows_subsystem = "windows"; filesync_app::run()
crates/app/src/lib.rs           run(): plugins, state, commands, setup
crates/app/src/views.rs         IPC view types + conversions from engine types
crates/app/src/settings.rs      SettingsStore, check_name, write_atomic
crates/app/src/recent.rs        RecentStore
crates/app/src/folders.rs       inspect_folder, device_tiles, reason_of
crates/app/src/core.rs          AppCore: compare, selection, query, sync
crates/app/src/session.rs       Session (one compare and its selection)
crates/app/src/progress.rs      Throttle, ProgressSink, taskbar()
crates/app/src/commands.rs      #[tauri::command] wrappers, event names
crates/app/src/drives.rs        drive-letter watcher thread
crates/app/src/look.rs          Mica + accent colours (Windows)
ui/main.tsx                     mount, native behaviour, theme, demo switch
ui/App.tsx                      view router
ui/state.ts                     AppState, actions, reducer
ui/api.ts                       Api interface, realApi, ApiContext/useApi
ui/bindings/*.ts                generated by ts-rs (committed)
ui/lib/format.ts                fmtBytes, fmtCount, plural, relativeTime, fmtDuration, middleTruncate, fmtTime
ui/lib/text.ts                  every user-facing sentence built from data
ui/lib/rate.ts                  RateMeter (speed + time left)
ui/lib/native.ts                context menu + browser shortcuts
ui/lib/theme.ts                 data-theme, accent variables, mica class
ui/styles/tokens.css            light/dark design tokens
ui/styles/base.css              base + native CSS
ui/components/Icon.tsx          line icons (SVG, from the mockups)
ui/components/controls.tsx      Button, Segmented, Checkbox, Bar, Dialog, Menu
ui/screens/start/               StartScreen, FolderPanel, RecentList, FolderChooser
ui/screens/compare/             Scanning, CompareScreen, Totals, Warnings, FolderTree, BottomBar
ui/screens/files/FileList.tsx
ui/screens/sync/                SyncScreen, DoneScreen
ui/screens/settings/SettingsDialog.tsx
ui/demo/demoApi.ts              fake Api driven by fixtures, DEV only
ui/demo/fixtures.ts             data matching the mockups
ui/test/setup.ts                jest-dom matchers
ui/test/fakeApi.ts              makeFakeApi(overrides) for component tests
```

Interface tests sit next to their files (`*.test.ts(x)`). Rust app tests are `#[cfg(test)]` modules, plus `crates/app/tests/` for anything touching real temporary folders.

---

### Task 1: Engine: folder identity before and during a sync

**Files:**
- Modify: `crates/engine/src/engine.rs`, `crates/engine/src/exec.rs`, `crates/engine/src/lib.rs`
- Modify: `crates/cli/src/main.rs`, `crates/cli/src/output.rs`
- Test: `crates/engine/tests/e2e.rs`, `crates/engine/tests/control.rs`

**Interfaces:**
- Produces: `SyncError::FolderGone { side: Side }`, next to `FolderChanged { side }`.
- Produces: `pub fn wait_until_reachable(paths: &PerSide<PathBuf>, cancel: &AtomicBool) -> Result<(), CompareError>` in `engine.rs`, re-exported from `lib.rs`. This is today's private function, made public. Callers run it before `Engine::sync` so a waking NAS isn't reported as gone.

- [ ] **Step 1: Write the failing tests**
  - `e2e.rs::sync_reports_a_deleted_folder_as_gone`:
    - Compare two temporary folders in Mirror mode.
    - Delete the left folder.
    - `engine.sync(..)` returns `Err(SyncError::FolderGone { side: Side::Left })`, and nothing is written on the right.
  - `e2e.rs::wait_until_reachable_reports_the_missing_side`:
    - Two existing folders give `Ok(())`.
    - A missing right folder gives `Err(CompareError::Unreachable { side: Side::Right, .. })`.
  - `control.rs::resume_rechecks_both_folders`:
    - **Setup:**
      - Use `HookFs` with `.reachable(|root| !(root == right_root && swapped))`, where `swapped` is an `Arc<AtomicBool>` starting false.
      - The plan has 4 copies to the right, with `parallel_copies: 1`.
      - Pause from the sink when the first `OpFinished` arrives.
    - **Swap:** set `swapped`, then resume.
    - **Expected:**
      - after `Resumed`, the next event is `ConnectionLost { side: Right }`;
      - no `OpStarted` comes between `Resumed` and the later `ConnectionBack { side: Right }`.
    - **Then:** clear `swapped` and call `control.retry_now()`. The run ends `Completed` with all 4 copies `Done`.
  - `control.rs::connection_back_rechecks_the_other_folder`:
    - **Setup:** the right folder is lost: its first copy fails, and `reachable(right)` is false. While it is lost, the left becomes unreachable too.
    - **Reconnect:** the right comes back.
    - **Expected:** `ConnectionBack { side: Right }` is followed by `ConnectionLost { side: Left }`, before any further `OpStarted`.
    - **Finish:** clear the left flag and retry. The run ends `Completed`.

- [ ] **Step 2: Run them to make sure they fail**

Run: `cargo test -p filesync-engine --test e2e --test control -- gone rechecks wait_until`
Expected: FAIL (`FolderGone` doesn't exist, `wait_until_reachable` is private, no re-check).

- [ ] **Step 3: Implement**
  - **`Engine::sync`:** for each side, `platform.resolve(path)` failing gives `FolderGone { side }`. Resolving to another `location.id()` gives `FolderChanged { side }`. Update the doc comments.
  - **`exec.rs`:** whenever workers leave a wait, the worker that ends the wait checks both roots before any op runs. That is the worker that sends `Resumed`, or the one that sends `ConnectionBack`.
    - It calls `fs.reachable`, right first, then left.
    - Don't hold the gate lock during `fs.reachable`. Use the `checking` flag, as `reconnected` does.
    - If a root is unreachable, send `ConnectionLost { side }` and wait exactly as a lost connection waits (`retry_every`, `retry_now`, cancel), then `ConnectionBack { side }`, and check both again.
    - Move the waiting loop out of `reconnected` into one helper that both paths use.
    - `SameFolders::reachable` already includes the identity check, so a swapped drive reads as unreachable.
  - **CLI:** map `FolderGone` to the same exit code as `FolderChanged`, with text from a new `folder_gone_text(side)`: `"The From folder can't be found. Reconnect it and compare again."` (or "To").

- [ ] **Step 4: Run the engine suite**

Run: `cargo test -p filesync-engine` and `cargo test -p filesync-cli`
Expected: PASS, including the existing `FolderChanged` and `control.rs` tests.

- [ ] **Step 5: Commit**: `engine: report a gone folder before a sync and re-check folders after a pause`

---

### Task 2: Engine: small additions for the app

**Files:**
- Modify: `crates/engine/Cargo.toml`, `src/summary.rs`, `src/paths.rs` (only if `fold` needs `pub`), `src/platform/mod.rs`, `src/platform/windows.rs`, `src/model.rs`, `src/selection.rs`, `src/fs.rs`
- Test: in-module tests, `tests/platform.rs`

**Interfaces:**
- Produces: `query_items` matches `ItemQuery.search` against the item's **key**, with the needle folded the way keys are (NFC + lowercase). Callers see no change.
- Produces: `pub fn drive_mask() -> u32` in `platform` (re-exported as `platform::drive_mask`).
  - On Windows it is `GetLogicalDrives()`: bit 0 is A:, bit 2 is C:.
  - Elsewhere it is `0`.
- Produces: a disconnected mapped drive whose server is unknown is named `"Network drive (Z:)"`.
- Produces: cargo feature `ts = ["dep:ts-rs"]`, with `ts-rs = { version = "12", optional = true }`.
  - It adds `#[cfg_attr(feature = "ts", derive(ts_rs::TS))]` to `Side`, `Mode`, `Kind`, `Category`, `Resolution`, `DeviceKind` and `ProblemKind`.
  - Their existing serde camelCase names flow into TS: `"twoWay"`, `"keepBoth"`, `"deletedOnRight"`…

- [ ] **Step 1: Write the failing tests**
  - `summary.rs::search_ignores_case_and_unicode_form`:
    - **Items:** `Café/Notes.TXT` (NFC é) and `Other/a.txt`.
    - **Search `"CAFE\u{301}"`** (NFD): total 1, and that row's path is `Café/Notes.TXT`.
    - **Search `"notes.txt"`:** total 1.
  - `windows.rs::mapped_drive_names`:
    - `mapped_drive_name("homenas", 'Z') == "HOMENAS"`
    - `mapped_drive_name("", 'Z') == "Network drive (Z:)"`
  - `tests/platform.rs::drive_mask_has_the_system_drive`: the bit for the letter in `%SystemDrive%` is set (Windows only).
- [ ] **Step 2: Run them to make sure they fail**: `cargo test -p filesync-engine search_ignores mapped_drive drive_mask` gives FAIL.
- [ ] **Step 3: Implement** the three changes, plus the `ts` feature. `devices()` uses `mapped_drive_name`.
- [ ] **Step 4: Verify**

Run:
- `cargo test -p filesync-engine`
- `cargo build -p filesync-engine --features ts`
- `cargo clippy -p filesync-engine --all-targets --features ts -- -D warnings`

Expected: PASS.
- [ ] **Step 5: Commit**: `engine: search on keys, drive mask, mapped drive names, ts bindings feature`

---

### Task 3: App scaffold (Tauri 2 + React + Vite + tests)

**Files:**
- Create: `package.json`, `tsconfig.json`, `vite.config.ts`, `index.html`, `.cargo/config.toml`
- Create: `ui/main.tsx`, `ui/App.tsx`, `ui/App.test.tsx`, `ui/test/setup.ts`
- Create: `crates/app/{Cargo.toml, build.rs, tauri.conf.json, capabilities/default.json, icons/source.svg, src/main.rs, src/lib.rs}`
- Modify: `.gitignore`

**Interfaces:**
- Produces:
  - the Tauri command `app_version() -> String` (the package version);
  - `filesync_app::run()`;
  - npm scripts `dev` (vite), `build` (`tsc --noEmit && vite build`), `typecheck`, `test` (`vitest run`), `tauri` (`tauri`).

- [ ] **Step 1: Interface tooling**
  - Install the packages with `npm install`: runtime packages under `dependencies`, the rest under `devDependencies` (see Tech Stack).
  - `vite.config.ts`:
    - `server: { port: 1420, strictPort: true }`, `clearScreen: false`, `build.outDir: "dist"`;
    - `test: { environment: "jsdom", setupFiles: ["ui/test/setup.ts"], include: ["ui/**/*.test.{ts,tsx}"] }`.
  - `ui/test/setup.ts` imports `@testing-library/jest-dom/vitest`.
  - `.gitignore` adds `node_modules/`, `dist/` and `shots/`.
- [ ] **Step 2: Rust crate**
  - Create `crates/app` with `cargo add` (tauri 2, the three plugins 2.x, serde, serde_json, ts-rs 12, filesync-engine with `features = ["ts"]`, tempfile as a dev-dependency) and `tauri-build` 2 as a build-dependency.
  - `.cargo/config.toml`:

    ```toml
    [env]
    TS_RS_EXPORT_DIR = { value = "ui/bindings", relative = true }
    TS_RS_LARGE_INT = "number"
    ```

  - `tauri.conf.json`:

    ```json
    {
      "$schema": "https://schema.tauri.app/config/2",
      "productName": "FileSync",
      "version": "0.1.0",
      "identifier": "com.filesync.desktop",
      "build": {
        "beforeDevCommand": { "script": "npm run dev", "cwd": "../.." },
        "beforeBuildCommand": { "script": "npm run build", "cwd": "../.." },
        "devUrl": "http://localhost:1420",
        "frontendDist": "../../dist"
      },
      "app": {
        "windows": [{ "label": "main", "title": "FileSync", "width": 1000, "height": 720,
                      "minWidth": 760, "minHeight": 560, "transparent": true, "visible": false,
                      "dragDropEnabled": true }],
        "security": { "csp": "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:" }
      },
      "bundle": { "active": true, "targets": ["nsis"],
                  "icon": ["icons/32x32.png", "icons/128x128.png", "icons/128x128@2x.png", "icons/icon.ico"],
                  "windows": { "nsis": { "installMode": "currentUser" } } }
    }
    ```

  - `capabilities/default.json`: window `main`, permissions `core:default`, `core:window:allow-show`, `core:window:allow-destroy`, `dialog:allow-open`, `notification:default`.
- [ ] **Step 3: Icon**
  - `icons/source.svg`: 1024×1024. A rounded square (rx 224) in `#005FB8`. On it, two white line arrows, stroke 72, round caps: → above ←.
  - Run `npx tauri icon crates/app/icons/source.svg -o crates/app/icons`.
- [ ] **Step 4: Write the failing test**
  - `ui/App.test.tsx` `shows the version`: `mockIPC` answers `app_version` with `"0.1.0"`, and `App` renders the text `FileSync 0.1.0`.
  - This placeholder `App` is replaced in Task 11.
- [ ] **Step 5: Implement**
  - `run()` builds the app with the three plugins and `generate_handler![app_version]`.
  - `main.rs` has `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`.
  - The placeholder `App` calls `app_version` and then `getCurrentWindow().show()`.
- [ ] **Step 6: Verify**
  - `npm run typecheck`, `npm test`, `npm run build`, `cargo build -p filesync-app`, and clippy all pass.
  - Run `npm run tauri dev` in the background. Within 90 s a window titled "FileSync" shows "FileSync 0.1.0". Screenshot it (PowerShell `System.Drawing` screen capture, saved to `shots/`) and read it.
  - Stop only the processes you started.
- [ ] **Step 7: Commit**: `app: Tauri 2 + React scaffold`

---

### Task 4: View types and conversions

**Files:**
- Create: `crates/app/src/views.rs`
- Generated: `ui/bindings/*.ts`

**Interfaces:**
- Consumes: the engine types (Tasks 1–2).
- Produces the IPC contract below, used by every later task.
  - Every type derives `Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS` and has `#[serde(rename_all = "camelCase")]` and `#[ts(export)]`.
  - Enums with data also have `#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]`.
  - If ts-rs rejects `rename_all_fields`, put `#[serde(rename_all = "camelCase")]` on each struct variant instead.
  - If any binding still says `bigint`, add `#[ts(type = "number")]` to those fields.

```rust
pub struct Sides<T> { pub left: T, pub right: T }
pub struct DeviceView { pub kind: DeviceKind, pub name: String }   // name is never empty
pub struct SpaceView { pub free: u64, pub total: u64 }
pub struct DeviceTile { pub device: DeviceView, pub root: String, pub space: Option<SpaceView>, pub used_before: bool }
pub enum UnreachableReason { NotFound, NotAFolder, NoAccess, CantReach, NotConnected, TimedOut, Other { detail: String } }
pub enum FolderStatus {
    Ready { path: String, device: DeviceView, space: Option<SpaceView> },
    Unreachable { path: String, reason: UnreachableReason, server: Option<String> },
}
pub struct WindowLook { pub mica: bool, pub accent_light: String, pub accent_dark: String } // "#rrggbb"
pub struct ScanProgressView { pub side: Side, pub entries: u64 }
pub struct SideView { pub path: String, pub device: DeviceView }
pub struct CountView { pub files: u64, pub bytes: u64 }
pub struct TotalsView { pub new: CountView, pub changed: CountView, pub remove: CountView, pub same: CountView, pub conflicts: u64 }
pub enum WarningView {
    Removes { side: Side, count: u64, first: Vec<String> },
    ReplacesNewer { count: u64, first: Vec<String> },
    Conflicts { count: u64, first: Vec<String> },
}
pub enum GuardView { EmptySourceMirror, NotEnoughSpace { side: Side, need: u64, free: u64 }, LargeRemoval { side: Side, count: u64, of: u64 } }
pub enum SkipReasonView { Link, NameClash, Unreadable { detail: String } }
pub struct SkippedView { pub path: String, pub reason: SkipReasonView }
pub struct ReviewView {
    pub totals: TotalsView, pub write_bytes: Sides<u64>, pub remove_files: Sides<u64>,
    pub free_bytes: Sides<Option<u64>>, pub warnings: Vec<WarningView>, pub deleted_on_right: u64,
    pub skipped: Vec<SkippedView>, pub guards: Vec<GuardView>,
}
pub struct FolderRowView {
    pub path: String, pub key: String, pub loose_files: bool, pub new: u64, pub changed: u64,
    pub remove: u64, pub conflicts: u64, pub transfer_bytes: u64, pub has_subfolders: bool, pub left_out: bool,
}
pub struct CompareView { pub mode: Mode, pub sides: Sides<SideView>, pub review: ReviewView, pub rows: Vec<FolderRowView> }
pub enum CompareOutcome { Compared { view: CompareView }, Overlap, Unreachable { side: Side, detail: String }, Cancelled }
pub struct RowsUnder { pub parent: String, pub rows: Vec<FolderRowView> }
pub struct SelectionResult { pub review: ReviewView, pub rows: Vec<RowsUnder> }
pub struct ItemQueryView { pub categories: Vec<Category>, pub search: String, pub offset: u32, pub limit: u32 }
pub struct MetaView { pub size: u64, pub modified_ms: i64 }
pub enum ActionView { Nothing, Copy { to: Side }, Replace { on: Side }, Remove { from: Side }, RenameCase { on: Side }, KeepBoth }
pub enum ConflictView { BothNew, BothChanged, ChangedAndDeleted { deleted_on: Side }, KindMismatch }
pub enum NoteView { ReplacesNewer, NewerOnRight, DeletedOnRight, KindMismatch, Conflict { conflict: ConflictView }, Blocked { reason: SkipReasonView } }
pub struct ItemRowView {
    pub path: String, pub key: String, pub kind: Kind, pub category: Category, pub action: ActionView,
    pub note: Option<NoteView>, pub resolution: Option<Resolution>, pub included: bool,
    pub left: Option<MetaView>, pub right: Option<MetaView>,
}
pub struct ItemPage { pub rows: Vec<ItemRowView>, pub total: u32 }
pub enum RunStateView { Connecting, Running, Paused, Waiting { side: Side }, Finished }
pub struct ProgressView { pub state: RunStateView, pub bytes_done: u64, pub bytes_total: u64, pub ops_done: u32, pub ops_total: u32, pub current: Option<String> }
pub enum RunEndView { Completed, Cancelled, DiskFull { side: Side } }
pub struct DoneCountsView { pub copied: u64, pub replaced: u64, pub removed: u64, pub removed_folders: u64, pub renamed: u64, pub skipped: u64 }
pub struct ProblemView { pub path: String, pub kind: ProblemKind, pub detail: String }
pub struct ReportView {
    pub end: RunEndView, pub counts: DoneCountsView, pub problems: Vec<ProblemView>, pub bytes_copied: u64,
    pub seconds: f64, pub has_log: bool, pub restore_sides: Vec<Side>, pub state_error: Option<String>,
}
pub enum SyncOutcome {
    Done { report: ReportView }, Blocked { guards: Vec<GuardView> }, NeedsConfirmation { guards: Vec<GuardView> },
    FolderGone { side: Side }, FolderChanged { side: Side }, CancelledBeforeStart,
}
pub struct RecentSideView { pub device: DeviceView, pub path: Option<String>, pub short_path: String }
pub struct RecentView { pub id: String, pub left: RecentSideView, pub right: RecentSideView, pub mode: Mode, pub used_at_ms: i64 }
pub struct SettingsView { pub always_leave_out: Vec<String>, pub built_in: Vec<String> }
pub enum SettingsError { Empty, IsPath, EverythingWildcard, BadCharacter, TooLong, Duplicate, CouldNotSave { detail: String } }
pub enum SettingsResult { Saved { settings: SettingsView }, Rejected { error: SettingsError } }
pub enum AppError { NoSession, Busy, BadPath { path: String }, NotApplicable, Io { detail: String } }
```

The conversion functions, all in `views.rs`:
- `display_path(&Path) -> String`: `\\?\UNC\srv\sh\x` becomes `\\srv\sh\x`; `\\?\C:\x` becomes `C:\x`; `/` becomes `\`.
- `rel_display(&RelPath) -> String`: `/` becomes `\`.
- `device_view(&DeviceInfo) -> DeviceView`: an empty name becomes `"Unknown device"`.
- `side_view(&FolderRef) -> SideView`.
- `review_view(&Summary, &[Guard], free: &PerSide<u64>) -> ReviewView`: a free value of `u64::MAX` becomes `None`. The `first` lists use `rel_display`.
- `folder_row_view(&FolderRow) -> FolderRowView`.
- `meta_view(&Meta) -> MetaView`: `modified_ms = mtime_ns.div_euclid(1_000_000)`.
- `action_view(Action) -> ActionView`.
- `note_view(&Note) -> NoteView`.
- `item_row_view(&ItemRow, &Selection) -> ItemRowView`: `resolution` comes from `sel.resolutions`.
- `report_view(&RunReport) -> ReportView`:
  - `seconds` is `finished − started`, in seconds as `f64`;
  - `has_log` is `log_path.is_some()`;
  - `restore_sides` lists the sides whose `restore_dirs` is `Some`, left first.

- [ ] **Step 1: Write the failing tests** (`views.rs` tests):
  - `display_paths_drop_long_prefixes`: the three cases above.
  - `meta_times_become_milliseconds`: `mtime_ns = 1_797_000_000_123_456_789` gives `modified_ms = 1_797_000_000_123`; `-1_500_000` gives `-2`.
  - `guards_serialize_tagged`: `serde_json::to_value(GuardView::NotEnoughSpace{side: Side::Right, need: 5, free: 3})` equals `json!({"type":"notEnoughSpace","side":"right","need":5,"free":3})`, and `EmptySourceMirror` gives `{"type":"emptySourceMirror"}`.
  - `conflict_fields_are_camel_case`: `ConflictView::ChangedAndDeleted{deleted_on: Side::Left}` gives `{"type":"changedAndDeleted","deletedOn":"left"}`.
  - `mode_and_category_names`: `Mode::TwoWay` gives `"twoWay"`, and `Category::DeletedOnRight` gives `"deletedOnRight"`.
  - `unknown_free_space_is_none`: `free = PerSide::new(u64::MAX, 7)` gives `free_bytes == Sides { left: None, right: Some(7) }`.
  - `report_lists_restore_sides_left_first`: a `RunReport` with both restore dirs gives `restore_sides == [Left, Right]`, and `has_log` follows `log_path`.
  - `empty_device_name_is_unknown_device`.
- [ ] **Step 2: Run them to make sure they fail**: `cargo test -p filesync-app views` gives FAIL.
- [ ] **Step 3: Implement** `views.rs`, and add `mod views;` (pub) to `lib.rs`.
- [ ] **Step 4: Verify**

Run:
- `cargo test -p filesync-app`: PASS.
- `ls ui/bindings`: lists `GuardView.ts`, `Side.ts`, `Mode.ts`, …
- `grep -r bigint ui/bindings`: no output.
- `npm run typecheck`: PASS.
- [ ] **Step 5: Commit**: `app: IPC view types and TypeScript bindings`, including `ui/bindings`.

---

### Task 5: Settings and Recent stores

**Files:**
- Create: `crates/app/src/settings.rs`, `crates/app/src/recent.rs`

**Interfaces:**
- Consumes: `SettingsView`, `SettingsError`, `RecentView` and `RecentSideView` from Task 4, plus `filesync_engine::{excludes::DEFAULT_EXCLUDES, Location, FolderRef, DeviceInfo, Mode, Platform}`.
- Produces:

```rust
// settings.rs
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()>     // <path>.tmp then rename over
pub fn check_name(name: &str, existing: &[String]) -> Result<String, SettingsError> // returns the trimmed name
pub struct SettingsStore { /* path, names */ }
impl SettingsStore {
    pub fn open(data_dir: &Path) -> SettingsStore            // settings.json; missing/corrupt → empty
    pub fn names(&self) -> &[String]
    pub fn view(&self) -> SettingsView                       // built_in = DEFAULT_EXCLUDES
    pub fn add(&mut self, name: &str) -> Result<(), SettingsError>   // validates, then saves
    pub fn remove(&mut self, name: &str) -> Result<(), SettingsError> // case-insensitive; saves
}
// recent.rs
pub const RECENT_MAX: usize = 10;
pub struct SideMemo { pub location: Location, pub path: PathBuf, pub device: DeviceInfo }
pub struct RecentEntry { pub id: String, pub left: SideMemo, pub right: SideMemo, pub mode: Mode, pub left_out: Vec<String>, pub used_at_ms: i64 }
pub struct RecentStore { /* path, entries */ }
impl RecentStore {
    pub fn open(data_dir: &Path) -> RecentStore              // recent.json; missing/corrupt → empty
    pub fn pair_id(left: &Location, right: &Location) -> String   // format!("{}|{}", left.id(), right.id())
    pub fn entries(&self) -> &[RecentEntry]                  // most recent first
    pub fn find(&self, id: &str) -> Option<&RecentEntry>
    pub fn upsert(&mut self, left: &FolderRef, right: &FolderRef, mode: Mode, now_ms: i64) -> io::Result<String> // returns id; keeps left_out; front; cap 10
    pub fn set_left_out(&mut self, id: &str, keys: Vec<String>) -> io::Result<()>
    pub fn remove(&mut self, id: &str) -> io::Result<()>
    pub fn views(&self, platform: &dyn Platform) -> Vec<RecentView>   // path = platform.locate(..) via display_path
    pub fn network_shares(&self) -> Vec<(String, String)>   // unique (server, share), first-seen order
}
pub fn short_path(loc: &Location) -> String   // Volume{rel}: rel with '\' ("" at the root); Network{share,rel}: share or share\rel
```

- **`settings.json`** is `{"version":1,"alwaysLeaveOut":[…]}`.
- **`recent.json`** is `{"version":1,"entries":[…]}`. It uses the engine's serde forms for `Location`, `DeviceInfo` and `Mode`.
- **A save failure** on `add`/`remove` returns `CouldNotSave { detail }` and leaves the in-memory list unchanged.
- **`check_name` rules, in order:**
  1. Trim the name.
  2. Empty: `Empty`.
  3. Contains `/` or `\`: `IsPath`.
  4. Only `*` characters: `EverythingWildcard`.
  5. Contains any of `<>:"|?` or a control character: `BadCharacter`.
  6. More than 255 characters: `TooLong`.
  7. Equal, ignoring case, to an existing name or a `DEFAULT_EXCLUDES` entry: `Duplicate`.

- [ ] **Step 1: Write the failing tests**
  - **settings:**
    - `check_name_rules`: table-driven:

      | Input | Result |
      |---|---|
      | `"  node_modules "` | `Ok("node_modules")` |
      | `""` | `Empty` |
      | `"a/b"` | `IsPath` |
      | `"**"` | `EverythingWildcard` |
      | `"a?b"` | `BadCharacter` |
      | 256 × `"a"` | `TooLong` |
      | `"THUMBS.DB"` | `Duplicate` |
      | `"*.tmp"` | `Ok` |
    - `added_names_survive_reopen`.
    - `remove_ignores_case`.
  - **recent:**
    - `upsert_moves_to_front_and_caps_at_ten`: 11 distinct pairs give 10 entries, and the oldest is gone.
    - `upsert_keeps_left_out_and_updates_mode`.
    - `short_paths`: `Volume{rel:"Projects/Website"}` gives `"Projects\Website"`; `Network{share:"Media", rel:"Photos"}` gives `"Media\Photos"`; a root gives `""`.
    - `recent_locates_by_identity`: use a `FakePlatform` whose `locate` returns `Some("F:\\Projects")` for serial `0xAB` and `None` for serial `0xCD`. The view paths are `Some("F:\\Projects")` and `None`, and the device names come from the memo.
    - `network_shares_are_unique`.
  - **both:** `corrupt_files_start_empty`: write `"{not json"` to both files, then open both stores and get empty lists.
- [ ] **Step 2: Run them to make sure they fail**: `cargo test -p filesync-app settings recent` gives FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them to make sure they pass**: `cargo test -p filesync-app` gives PASS.
- [ ] **Step 5: Commit**: `app: settings and Recent stores`

---

### Task 6: Folder checks and device tiles

**Files:**
- Create: `crates/app/src/folders.rs`

**Interfaces:**
- Consumes: `FolderStatus`, `UnreachableReason`, `DeviceTile` and `DeviceView` (Task 4), plus `filesync_engine::{Platform, platform::{parse_unc, WAKE_TIMEOUT}, paths::long_path}`.
- Produces:

```rust
pub fn reason_of(e: &io::Error) -> UnreachableReason
pub fn server_of(path: &str) -> Option<String>     // UNC server, uppercased; None otherwise
pub fn inspect_folder(platform: &dyn Platform, path: &str, timeout: Duration) -> FolderStatus
pub fn device_tiles(platform: &dyn Platform, shares_used_before: &[(String, String)]) -> Vec<DeviceTile>
```

- **`reason_of` mappings:**

  | Error | Reason |
  |---|---|
  | raw OS errors 2 and 3, or `ErrorKind::NotFound` | `NotFound` |
  | 5, or `PermissionDenied`; also 1326 and 86 (logon failure) | `NoAccess` |
  | 53, 67, 64, 1231, 1232 and 121 | `CantReach` |
  | 15 and 21 (drive missing or not ready) | `NotConnected` |
  | 267 (a file, not a directory) | `NotAFolder` |
  | anything else | `Other { detail: e.to_string() }` |

- **`inspect_folder`:**
  - Trim the path. An empty path gives `Unreachable NotFound`.
  - On a helper thread (wait up to `timeout`, which leaves the thread detached), run `metadata(long_path(p))`:
    - not a directory: `NotAFolder`;
    - otherwise `read_dir(..)`.
  - A failure gives `Unreachable { reason: reason_of(&e), server }`. The timeout gives `TimedOut`.
  - `server` is `server_of(path)`.
  - On success: `Ready { path: <trimmed input>, device: device_view(platform.resolve(p)?.device), space: platform.space(p).ok().map(SpaceView) }`. A resolve error is mapped with `reason_of`.
- **`device_tiles`:**
  - `platform.devices()` gives tiles with `used_before: false`.
  - Each share used before gives a `Network` tile: name = server uppercased, root `\\server\share`, `space: None`, `used_before: true`.
  - Sort Internal, then External, then Network. Keep the original order within each kind.

- [ ] **Step 1: Write the failing tests**
  - `reason_of_maps_os_errors`: every row of the table above, using `io::Error::from_raw_os_error`.
  - `existing_folder_is_ready`: a temporary folder with the real platform gives `Ready`, `device.kind == Internal`, `space.is_some()`.
  - `file_is_not_a_folder`.
  - `missing_folder_is_not_found`.
  - `server_of_names_unc_servers`: `server_of(r"\\homenas\Backup\x") == Some("HOMENAS")`, `server_of(r"\\?\UNC\nas\s") == Some("NAS")` and `server_of(r"C:\x") == None`.
  - `tiles_sorted_with_shares_used_before`: a `FakePlatform` with Z: network, C: internal "This PC" and E: external, plus shares `[("homenas","Backup")]`, gives roots `["C:\\","E:\\","Z:\\","\\\\homenas\\Backup"]`. The last tile's name is `"HOMENAS"`.
- [ ] **Step 2: Run them to make sure they fail**: `cargo test -p filesync-app folders` gives FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them to make sure they pass.**
- [ ] **Step 5: Commit**: `app: folder checks and device tiles`

---

### Task 7: Session: compare, selection, folder rows, file query

**Files:**
- Create: `crates/app/src/session.rs`, `crates/app/src/core.rs`
- Test: `crates/app/tests/session.rs`

**Interfaces:**
- Consumes: Tasks 4–6, plus `filesync_engine::{Engine, CompareRequest, Compared, Selection, ScanProgress, summary::{summarize, folder_rows, query_items}, guards::check_guards, CompareError}`.
- Produces:

```rust
// session.rs: one finished compare and what the user chose.
pub struct Session { pub compared: Arc<Compared>, pub selection: Selection, pub free: PerSide<u64>,
                     pub recent_id: String, pub last_report: Option<RunReport>, pub syncing: bool }
// core.rs
pub fn checked_rel(s: &str) -> Result<RelPath, AppError>   // BadPath for "." / ".." parts, ':' , a leading "\\" or "//"
pub struct AppCore { pub engine: Engine, pub recent: Mutex<RecentStore>, pub settings: Mutex<SettingsStore>, /* private: session, compare_cancel, running */ }
impl AppCore {
    pub fn new(data_dir: PathBuf, platform: Arc<dyn Platform>, fs: Arc<dyn Fs>) -> AppCore
    pub fn for_os(data_dir: PathBuf) -> AppCore
    pub fn compare(&self, left: &str, right: &str, mode: Mode, progress: &(dyn Fn(ScanProgress) + Sync)) -> Result<CompareOutcome, AppError>
    pub fn cancel_compare(&self)
    pub fn folder_rows(&self, parent: &str) -> Result<Vec<FolderRowView>, AppError>
    pub fn set_left_out(&self, key: &str, left_out: bool, expanded: &[String]) -> Result<SelectionResult, AppError>
    pub fn set_loose_files(&self, parent: &str, included: bool, expanded: &[String]) -> Result<SelectionResult, AppError>
    pub fn set_opted_in(&self, key: &str, opted_in: bool, expanded: &[String]) -> Result<SelectionResult, AppError>
    pub fn set_resolution(&self, key: &str, resolution: Option<Resolution>, expanded: &[String]) -> Result<SelectionResult, AppError>
    pub fn query_items(&self, q: &ItemQueryView) -> Result<ItemPage, AppError>
}
```

- **`compare`:**
  - `Busy` while a sync runs.
  - Make a new `Arc<AtomicBool>`, and store it so `cancel_compare` can set it.
  - Run `engine.compare(&CompareRequest { left, right, mode, always_leave_out: settings.names() }, progress, &cancel)`.
  - On `Ok`:
    1. Read free space once: `engine.platform().space(&side.path)`, with `u64::MAX` when unknown (ruling A3).
    2. `recent.upsert(..)`, using the current time in ms.
    3. Seed `selection.left_out` from that Recent entry's `left_out`, skipping any that fail `checked_rel`.
    4. Store the `Session`.
    5. Return `Compared { view }`, whose `rows` are `folder_rows(cmp, sel, RelPath::root())`.
  - `CompareError::{Overlap, Unreachable, Cancelled}` map to the outcomes with the same names.
- **Every selection method:**
  - `NoSession` without a session, and `Busy` while syncing.
  - It validates paths and keys with `checked_rel`.
  - It returns `SelectionResult`:
    - `review` comes from `summarize` + `check_guards` with the stored `free` (no new space reads);
    - `rows` has one `RowsUnder` per entry of `expanded`, with the root `""` always first.
  - `set_left_out` and `set_loose_files` also save `selection.left_out` to Recent (ruling A4).
  - `set_opted_in` only for an item whose note is `DeletedOnRight`. Otherwise `NotApplicable`.
  - `set_resolution` only in Two-way, on an item whose note is `Conflict(kind)` with `kind != KindMismatch`. Otherwise `NotApplicable`. `None` removes the resolution.
- **`query_items`:** `limit` is capped at 500.

- [ ] **Step 1: Write the failing tests** (`tests/session.rs`)

Use real temporary folders, `AppCore::new(tmp_data, platform::current(), Arc::new(RealFs))`, and a `make(dir, &[paths])` helper.
- `compare_returns_totals_rows_and_sides`: left has `a/1.txt` and `b/2.txt`, right is empty, Mirror mode.
  - `totals.new.files == 2`;
  - the root row paths are `["a", "b"]`;
  - `sides.left.device.kind == Internal`.
- `overlap_is_an_outcome`: right inside left gives `CompareOutcome::Overlap`.
- `missing_folder_is_unreachable`: gives `Unreachable { side: Left, .. }`.
- `cancel_from_progress_cancels`: the progress callback calls `core.cancel_compare()` on its first call, and the outcome is `Cancelled`. The left needs ≥ 2,000 files so progress fires.
- `untick_is_remembered_for_the_pair`:
  - Compare, then `set_left_out("a", true, &[])`.
  - Compare the same folders again: `totals.new.files == 1`, and row `a` has `left_out == true`.
- `set_left_out_returns_review_and_expanded_rows`: `expanded = ["a"]` gives `rows[0].parent == ""` and `rows[1].parent == "a"`.
- `loose_files_toggle`: root files `x.txt` and `y.txt`. `set_loose_files("", false, ..)` gives `totals.new.files == 0`, and the loose row has `left_out == true`.
- `opt_in_only_for_deleted_on_right`:
  - Run an Update sync once through `core.engine` (`NullSink`), delete `b/2.txt` on the right, then compare in Update.
  - `set_opted_in(key of b/2.txt, true)` gives `totals.new.files == 1`.
  - `set_opted_in(key of a/1.txt, true)` gives `Err(NotApplicable)`.
- `kind_mismatch_conflict_cannot_be_resolved`: in a first Two-way compare, `x` is a file on the left and a folder on the right. `set_resolution(key of x, Some(KeepLeft))` gives `Err(NotApplicable)`.
- `keep_both_changes_the_action`: in Two-way, both sides have `n.txt` with different sizes (a first-sync conflict). After `Some(KeepBoth)`, `query_items` shows `n.txt` with `action == KeepBoth` and `resolution == Some(KeepBoth)`.
- `rejects_unsafe_paths`: `folder_rows("../x")`, `set_left_out("a/../b", ..)` and `set_left_out("C:/x", ..)` all give `Err(BadPath { .. })`.
- `free_space_is_read_once`: wrap `platform::current()` in a counting platform. A compare followed by three `set_left_out` calls gives `space` calls `== 2`.
- `query_pages_and_search`:
  - 30 new files: `offset 10, limit 5` gives 5 rows and `total == 30`.
  - `limit 10_000` gives at most 500 rows.
  - `search "file-2"` filters.
- `settings_names_are_left_out`: `settings.add("node_modules")`, then compare: no row is named `node_modules`.
- [ ] **Step 2: Run them to make sure they fail**: `cargo test -p filesync-app --test session` gives FAIL.
- [ ] **Step 3: Implement** `session.rs` and `core.rs`.
- [ ] **Step 4: Run them to make sure they pass.**
- [ ] **Step 5: Commit**: `app: compare session, selection and file query`

---

### Task 8: Sync: progress, outcome, report

**Files:**
- Create: `crates/app/src/progress.rs`
- Modify: `crates/app/src/core.rs`
- Test: `crates/app/tests/sync.rs`, plus tests in `progress.rs`

**Interfaces:**
- Consumes: Task 7 and Task 1's `wait_until_reachable`.
- Produces:

```rust
// progress.rs
pub const PROGRESS_EVERY: Duration = Duration::from_millis(100);
pub struct Throttle { /* every, last */ }
impl Throttle { pub fn new(every: Duration) -> Throttle; pub fn ready(&self, now: Instant) -> bool } // true at most once per `every`
pub struct ProgressSink { /* state + Throttle + emit + clock */ }
impl ProgressSink {
    pub fn new(emit: Box<dyn Fn(ProgressView) + Send + Sync>) -> ProgressSink
    pub fn with_clock(emit: Box<dyn Fn(ProgressView) + Send + Sync>, clock: Box<dyn Fn() -> Instant + Send + Sync>) -> ProgressSink
    pub fn connecting(&self)                                  // emits state Connecting at once
}
impl EventSink for ProgressSink {}
pub enum TaskbarStatus { None, Normal, Paused }
pub fn taskbar(p: &ProgressView) -> (TaskbarStatus, Option<u64>)   // percent 0..=100 by bytes (ops when bytes_total == 0)
// core.rs additions
impl AppCore {
    pub fn sync(&self, confirmed: bool, progress: Box<dyn Fn(ProgressView) + Send + Sync>) -> Result<SyncOutcome, AppError>
    pub fn pause_sync(&self); pub fn resume_sync(&self); pub fn cancel_sync(&self); pub fn retry_sync_now(&self)
    pub fn is_syncing(&self) -> bool
    pub fn log_path(&self) -> Option<PathBuf>                  // from the last report
    pub fn restore_dir(&self, side: Side) -> Option<PathBuf>   // from the last report
}
```

**ProgressSink rules.** Events that update state without sending anything at once send when `Throttle::ready`.

| Event | What it does |
|---|---|
| `Started` | Sets the totals and the state `Running`. Sends at once. |
| `OpStarted` | Sets `current` to `rel_display(path)`. |
| `Bytes` | Sets `bytes_done`. |
| `OpFinished` | Increments `ops_done`. |
| `ConnectionLost` | State `Waiting { side }`. Sends at once. |
| `ConnectionBack`, `Resumed` | State `Running`. Sends at once. |
| `Paused` | State `Paused`. Sends at once. |
| `Finished` | State `Finished`. If `Completed`, `bytes_done = bytes_total` and `ops_done = ops_total`. Sends at once. |

**`taskbar` mapping:**

| State | Result |
|---|---|
| Connecting | `(Normal, None)` |
| Running | `(Normal, Some(pct))` |
| Paused or Waiting | `(Paused, Some(pct))` |
| Finished | `(None, None)` |

**`sync` flow:**
1. **Refuse:** `NoSession` without a session; `Busy` if a sync is already running.
2. **Set up:** clone `Arc<Compared>` and the `Selection`. Store `running = { control: Arc<Control>, wait_cancel: Arc<AtomicBool> }`, and mark the session as syncing. A drop guard clears both on every exit path.
3. **Wait:** call `sink.connecting()`, then `wait_until_reachable(paths, &wait_cancel)`.
   - `Err(Cancelled)` gives `Ok(CancelledBeforeStart)`.
   - `Err(Unreachable { side, .. })` gives `Ok(FolderGone { side })`.
4. **Run:** `engine.sync(&c, &sel, confirmed, &ExecOptions::default(), &control, &sink)`. The errors map to `Blocked`, `NeedsConfirmation`, `FolderGone` and `FolderChanged`. `Ok(report)` is stored in `session.last_report`, and `Done { report: report_view(&report) }` is returned.
5. **Controls:** `cancel_sync` sets both `wait_cancel` and `control.cancel()`. The others call `Control`. All of them do nothing when no sync is running.
6. **While syncing:** every selection method and `compare` return `Busy`.

- [ ] **Step 1: Write the failing tests**
  - `progress.rs` tests use a manual clock (`Arc<Mutex<Instant>>`) and a `Vec` collector:
    - `started_and_state_changes_emit_at_once`.
    - `bytes_events_are_throttled`:
      - 1,000 `Bytes` events at the same instant, right after `Started`, give exactly 1 emission (from `Started`).
      - Advance 100 ms, and one more `Bytes` gives 2 emissions, the last with that `bytes_done`.
    - `finished_completed_is_100_percent`.
    - `finished_cancelled_keeps_counts`.
    - `op_started_sets_current_with_backslashes`: `docs/a.txt` gives `docs\a.txt`.
    - `connection_lost_sets_waiting`.
    - `taskbar_states`: the table above, with the percent computed from bytes.
  - `tests/sync.rs`:
    - `sync_mirror_copies_and_reports`: 2 new files give `Done`, `counts.copied == 2`, `has_log`, `restore_sides == []`, and the final progress state is `Finished`.
    - `large_removal_needs_confirmation_then_runs`:
      - Left has `keep.txt`; right has `keep.txt` and 3 more files (75% removal).
      - `sync(false)` gives `NeedsConfirmation { guards: [LargeRemoval { side: Right, count: 3, of: 4 }] }`.
      - `sync(true)` gives `Done` with `counts.removed == 3`.
    - `sync_reports_folder_gone`: delete the right folder after compare, and get `FolderGone { side: Right }`.
    - `report_lists_restore_side_after_replace`: a changed file in Mirror gives `restore_sides == [Right]`, and `restore_dir(Right)` exists on disk.
    - `selection_is_busy_while_syncing`: the progress callback calls `core.set_left_out("a", true, &[])` and records `Err(Busy)`.
    - `cancel_from_progress_ends_cancelled`: 200 files. The callback calls `core.cancel_sync()` at the first `Running` view, and the outcome is `Done` with `end == Cancelled`.
- [ ] **Step 2: Run them to make sure they fail**: `cargo test -p filesync-app progress --test sync` gives FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them to make sure they pass.**
- [ ] **Step 5: Commit**: `app: sync with throttled progress and report`

---

### Task 9: Tauri wiring: commands, events, drive watcher, Windows look

**Files:**
- Create: `crates/app/src/commands.rs`, `crates/app/src/drives.rs`, `crates/app/src/look.rs`
- Modify: `crates/app/src/lib.rs`, `crates/app/Cargo.toml` (`windows` 0.101 under `cfg(windows)`, with the features `UI_ViewManagement` and `Wdk_System_SystemServices`, plus any others those APIs need, such as `UI` and `Win32_System_SystemInformation`)

**Interfaces:**
- Consumes: `AppCore` (Tasks 7–8), `folders`, `recent`, `settings` and `views`.
- Produces the Tauri commands below.
  - In JavaScript the argument names are camelCase: `leftOut`, `optedIn`. Each returns what `AppCore` returns.
  - Blocking work runs through `spawn_blocking`, with `State<'_, Arc<AppCore>>` cloned into it.

| Command | Arguments | Returns |
|---|---|---|
| `app_version` | – | `String` |
| `window_look` | – | `WindowLook` |
| `list_devices` | – | `Vec<DeviceTile>` |
| `inspect_folder` (async) | `path` | `FolderStatus` |
| `start_compare` (async) | `left, right, mode` | `Result<CompareOutcome, AppError>`, emitting `compare-progress` (`ScanProgressView`, throttled per side) |
| `cancel_compare` | – | `()` |
| `folder_rows` | `parent` | `Result<Vec<FolderRowView>, AppError>` |
| `set_left_out` | `key, leftOut, expanded` | `Result<SelectionResult, AppError>` |
| `set_loose_files` | `parent, included, expanded` | same |
| `set_opted_in` | `key, optedIn, expanded` | same |
| `set_resolution` | `key, resolution, expanded` | same |
| `query_items` | `query` | `Result<ItemPage, AppError>` |
| `start_sync` (async) | `confirmed` | `Result<SyncOutcome, AppError>`, emitting `sync-progress` (`ProgressView`) and setting the taskbar progress |
| `pause_sync`, `resume_sync`, `cancel_sync`, `retry_sync_now` | – | `()` |
| `open_log` | – | `Result<(), AppError>` (`NotApplicable` without a log) |
| `open_restore_folder` | `side` | `Result<(), AppError>` |
| `recent_list` | – | `Vec<RecentView>` |
| `recent_remove` | `id` | `Vec<RecentView>` |
| `settings_get` | – | `SettingsView` |
| `settings_add` | `name` | `SettingsResult` |
| `settings_remove` | `name` | `SettingsResult` |

- **Events:** `compare-progress`, `sync-progress`, and `drives-changed` (payload `null`).
- **Look:** `look::apply(&WebviewWindow) -> WindowLook` and `look::hex(r: u8, g: u8, b: u8) -> String` (lowercase `#rrggbb`).
- **Drive watcher:** `drives::DriveWatch { last: Option<u32> }` with `fn changed(&mut self, mask: u32) -> bool`. The first call is false; after that it is true when the mask differs.

**Wiring:**
- **Data folder:** `FILESYNC_DATA_DIR`, else `%LOCALAPPDATA%\FileSync`, else `app.path().app_local_data_dir()`.
- **Setup:**
  - `manage(Arc<AppCore>)`.
  - Apply the look to `main`.
  - Spawn the drive watcher: a 1 s loop over `platform::drive_mask()` that emits `drives-changed` on change.
  - Spawn a fallback that shows `main` after 3 s if it is still hidden.
- **`look::apply`:**
  - **Windows 11** (`RtlGetVersion` build ≥ 22000): `window.set_effects(EffectsBuilder::new().effect(Effect::Mica).build())`. `mica` is whether that returned `Ok`.
  - **Accent colours:** from `UISettings::GetColorValue`, using `AccentDark1` for light and `AccentLight2` for dark. The defaults are `#005fb8` and `#60cdff`.
  - **Not Windows:** `mica: false`, with the defaults.
  - `window_look` reads the accent colours again on every call.
- **Opening files:** `open_log` and `open_restore_folder` use `tauri_plugin_opener::OpenerExt::opener().open_path(..)` on paths **taken from `AppCore`'s last report, never from the interface**.
- **Taskbar:** `start_sync`'s emit closure calls `window.set_progress_bar(ProgressBarState { status, progress })` from `progress::taskbar`.

- [ ] **Step 1: Write the failing tests**
  - `look.rs::hex_is_lowercase_rrggbb`: `hex(0, 95, 184) == "#005fb8"`.
  - `drives.rs::first_mask_is_not_a_change`, then `changed_mask_is_a_change`, then `same_mask_is_not_a_change`.
- [ ] **Step 2: Run them to make sure they fail.**
- [ ] **Step 3: Implement** the commands, the setup and the modules. Register every command in `generate_handler!`.
- [ ] **Step 4: Verify**
  - `cargo test -p filesync-app` and clippy pass.
  - `npm run tauri dev` starts with no panic in its log, and the window appears (with Mica on Windows 11). Screenshot it and read the image.
  - Stop only the processes you started.
- [ ] **Step 5: Commit**: `app: Tauri commands, events, drive watcher and Windows look`

---

### Task 10: Interface foundation: styles, formatting, native behaviour, controls

**Files:**
- Create: `ui/styles/tokens.css`, `ui/styles/base.css`
- Create: `ui/lib/{format,text,native,theme}.ts`
- Create: `ui/components/{Icon,controls}.tsx`
- Tests: `*.test.ts(x)` beside them

**Interfaces:**
- Consumes: `ui/bindings`.
- Produces:

```ts
// format.ts
export function fmtBytes(n: number): string;      // see tests
export function fmtCount(n: number): string;      // en-US grouping: 1148 → "1,148"
export function plural(n: number, one: string, many: string): string;   // "1 file", "1,148 files"
export function relativeTime(thenMs: number, nowMs: number): string;
export function fmtDuration(seconds: number): string;   // "About 45 s left" … (see tests)
export function middleTruncate(path: string, max: number): string;
export function fmtTime(ms: number, locale?: string): string;    // Intl medium date + short time
// text.ts (shared; screen tasks add their own functions here)
export function modeLabel(m: Mode): string;          // "Mirror" | "Two-way" | "Update"
export function modeSentence(m: Mode): string;       // the three sentences from spec 5.1
// theme.ts
export function applyTheme(root: HTMLElement, look: WindowLook, dark: boolean): void;
// native.ts
export function installNativeBehavior(win: Window): () => void;
// controls.tsx / Icon.tsx
export function Button(p: { variant: "primary" | "secondary" | "link"; ... }): JSX.Element;
export function Segmented<T extends string>(p: { options: { value: T; label: string }[]; value: T; onChange(v: T): void; label: string }): JSX.Element;
export function Checkbox(p: { checked: boolean; disabled?: boolean; onChange(v: boolean): void; label: string }): JSX.Element;
export function Bar(p: { fraction: number; height?: number }): JSX.Element;
export function Dialog(p: { title: string; onClose(): void; children: React.ReactNode }): JSX.Element;
export function Menu(p: { label: string; items: { label: string; onSelect(): void }[] }): JSX.Element;
export function Icon(p: { name: IconName }): JSX.Element;
```

**Design tokens** (`tokens.css`):
- `:root` holds the light values. `:root[data-theme="dark"]` overrides them.
- The light values are those of the mockups.

| Token | Light | Dark |
|---|---|---|
| `--bg` | `#f3f3f3` | `#202020` |
| `--card` | `#fbfbfb` | `#2b2b2b` |
| `--card-border` | `#e5e5e5` | `#3a3a3a` |
| `--divider` | `#ededed` | `#333333` |
| `--text` | `#1a1a1a` | `#ffffff` |
| `--text-2` | `#424242` | `#d6d6d6` |
| `--text-3` | `#616161` | `#a8a8a8` |
| `--text-off` | `#9e9e9e` | `#6e6e6e` |
| `--control` | `#fbfbfb` | `#2d2d2d` |
| `--control-border` | `#d6d6d6` | `#454545` |
| `--track` | `#ececec` | `#3d3d3d` |
| `--warn-bg` | `#fff4ce` | `#433519` |
| `--warn-border` | `#f2dc9b` | `#6b5a26` |
| `--warn-icon` | `#9d5d00` | `#fce100` |
| `--warn-text` | `#5c4300` | `#f0d58a` |
| `--new-bg` | `#e3f1e3` | `#213a21` |
| `--new` | `#0f7b0f` | `#6ccb5f` |
| `--del-bg` | `#fcefd9` | `#3d2e14` |
| `--del` | `#9d5d00` | `#f7b955` |
| `--same-bg` | `#ececec` | `#333333` |
| `--same` | `#616161` | `#a8a8a8` |
| `--folder` | `#c58b00` | `#e0a82e` |
| `--danger` | `#c42b1c` | `#ff99a4` |

- **Accent:**
  - `--accent` is set by `applyTheme` from the `WindowLook`: `accentLight` in light mode, `accentDark` in dark mode.
  - `--accent-fg` is `#ffffff` in light mode and `#000000` in dark mode.
  - `--accent-tint: color-mix(in srgb, var(--accent) 12%, var(--card))`.
- **Mica:** with the `mica` class on `<html>`, `--bg` is `transparent`.
- **Shape and type:** `--r-control: 4px`, `--r-card: 8px`, and `--font-text` and `--font-display` as in Global Constraints.

**`base.css`:**
- `body { margin: 0; background: var(--bg); color: var(--text); font: 14px/20px var(--font-text); user-select: none; overscroll-behavior: none }`
- `.path { user-select: text }`
- `:focus-visible { outline: 2px solid var(--text); outline-offset: 1px }`
- `@media (prefers-reduced-motion: reduce) { * { transition: none !important; animation: none !important } }`

**Controls:**
- `Segmented` is a radio group; Left and Right arrows move.
- A disabled `Checkbox` ignores clicks.
- `Dialog`: `role="dialog"`, `aria-modal`, labelled by its title, focus trapped, Esc closes, focus returns to the opener.
- `Menu`: a button plus a `role="menu"` list, with Up/Down, Enter and Esc.
- `Icon`: 18px line icons, stroke 1.5. Copy the SVG paths that are in the mockup HTML; draw the rest in the same style. `IconName` is `pc`, `drive`, `server`, `swap`, `back`, `arrowRight`, `arrowBoth`, `folder`, `chevronRight`, `chevronDown`, `check`, `warning`, `info`, `plus`, `pencil`, `minus`, `equals`, `gear`, `close`, `search`, `file` or `link`.

- [ ] **Step 1: Write the failing tests**
  - `format.test.ts`:
    - `fmtBytes`:

      | Input | Output |
      |---|---|
      | 0 | `"0 B"` |
      | 999 | `"999 B"` |
      | 1000 | `"1 KB"` |
      | 1500 | `"1.5 KB"` |
      | 4_000_000 | `"4 MB"` |
      | 210_000_000 | `"210 MB"` |
      | 18_300_000_000 | `"18.3 GB"` |
      | 412_300_000_000 | `"412 GB"` |
      | 1e12 | `"1 TB"` |
      | 2.1e12 | `"2.1 TB"` |
      | 99_960 | `"100 KB"` |
      | 999_600 | `"1 MB"` |

      The rules: one decimal below 100, whole numbers from 100 up, no `.0`, and the unit is picked after rounding.
    - `fmtCount(1148) === "1,148"`.
    - `plural(1, "file", "files") === "1 file"` and `plural(1148, …) === "1,148 files"`.
    - `relativeTime`, with "now" at 2026-12-16 12:00 local:

      | Then | Output |
      |---|---|
      | 30 s ago | `"Just now"` |
      | 5 min ago | `"5 min ago"` |
      | 3 h ago, same day | `"Today"` |
      | yesterday 18:00 | `"Yesterday"` |
      | 2 days ago | `"2 days ago"` |
      | 9 days ago | `"Last week"` |
      | 2026-12-01 | `"Dec 1"` |
      | 2025-11-20 | `"Nov 20, 2025"` |
    - `fmtDuration`:

      | Seconds | Output |
      |---|---|
      | 45 | `"About 45 s left"` |
      | 85 | `"About 1 min 25 s left"` |
      | 83 | `"About 1 min 25 s left"` (seconds rounded to 5 above 60) |
      | 3725 | `"About 1 h 2 min left"` |
      | `Infinity` | `"Working out time left…"` |
    - `middleTruncate("C:\\Users\\jakub\\Documents\\Projects", 20) === "C:\\Users\\…\\Projects"`. A string within `max` is unchanged.
    - `fmtTime(Date.UTC(2026, 11, 9, 13, 5), "en-US")` contains `"Dec 9, 2026"`.
  - `text.test.ts`:
    - `modeSentence("mirror") === "The right side becomes an exact copy of the left."`
    - `modeSentence("update") === "New and newer files are copied to the right. Nothing is removed."`
    - `modeSentence("twoWay") === "Changes on either side are copied to the other."`
    - `modeLabel("twoWay") === "Two-way"`.
  - `native.test.ts`:
    - `contextmenu` is `defaultPrevented`.
    - Keydown F5, Ctrl+R, Ctrl+F, Ctrl+P, Ctrl+U, Ctrl+Plus and Ctrl+0 are prevented.
    - Ctrl+C and Ctrl+V in an `<input>` are not.
  - `theme.test.ts`:
    - `applyTheme(root, {mica: true, accentLight: "#005fb8", accentDark: "#60cdff"}, true)` sets `data-theme="dark"`, `--accent: #60cdff`, `--accent-fg: #000000` and the class `mica`.
    - With `mica: false` in light mode, there is no class, and `--accent` is `#005fb8`.
  - `controls.test.tsx`:
    - The Dialog closes on Esc, has `role="dialog"`, and gives focus back to the opener.
    - The Segmented moves on ArrowRight.
    - A disabled Checkbox ignores clicks.
    - Menu items are reachable with ArrowDown and run with Enter.
- [ ] **Step 2: Run them to make sure they fail**: `npm test` gives FAIL.
- [ ] **Step 3: Implement** everything above. Import both CSS files from `ui/main.tsx`.
- [ ] **Step 4: Verify**: `npm run typecheck` and `npm test` pass.
- [ ] **Step 5: Commit**: `ui: tokens, formatting, native behaviour and controls`

---

### Task 11: Interface plumbing: Api, state, shell, demo mode, screenshots

**Files:**
- Create: `ui/api.ts`, `ui/state.ts`, `ui/demo/{demoApi,fixtures}.ts`, `ui/test/fakeApi.ts`, `scripts/shot.ps1`
- Modify: `ui/App.tsx` (replacing the placeholder), `ui/main.tsx`, `ui/lib/theme.ts`
- Tests: `ui/api.test.ts`, `ui/state.test.ts`, `ui/App.test.tsx`

**Interfaces:**
- Consumes: `ui/bindings` and Task 10.
- Produces:

```ts
// api.ts: every backend or window call the interface makes.
export type DropEvent = { type: "over"; x: number; y: number } | { type: "drop"; x: number; y: number; paths: string[] } | { type: "leave" }; // CSS px
export interface Api {
  appVersion(): Promise<string>; windowLook(): Promise<WindowLook>; listDevices(): Promise<DeviceTile[]>;
  inspectFolder(path: string): Promise<FolderStatus>;
  startCompare(left: string, right: string, mode: Mode): Promise<CompareOutcome>; cancelCompare(): Promise<void>;
  folderRows(parent: string): Promise<FolderRowView[]>;
  setLeftOut(key: string, leftOut: boolean, expanded: string[]): Promise<SelectionResult>;
  setLooseFiles(parent: string, included: boolean, expanded: string[]): Promise<SelectionResult>;
  setOptedIn(key: string, optedIn: boolean, expanded: string[]): Promise<SelectionResult>;
  setResolution(key: string, resolution: Resolution | null, expanded: string[]): Promise<SelectionResult>;
  queryItems(query: ItemQueryView): Promise<ItemPage>;
  startSync(confirmed: boolean): Promise<SyncOutcome>;
  pauseSync(): Promise<void>; resumeSync(): Promise<void>; cancelSync(): Promise<void>; retrySyncNow(): Promise<void>;
  openLog(): Promise<void>; openRestoreFolder(side: Side): Promise<void>;
  recentList(): Promise<RecentView[]>; recentRemove(id: string): Promise<RecentView[]>;
  settingsGet(): Promise<SettingsView>; settingsAdd(name: string): Promise<SettingsResult>; settingsRemove(name: string): Promise<SettingsResult>;
  onCompareProgress(cb: (p: ScanProgressView) => void): Promise<() => void>;
  onSyncProgress(cb: (p: ProgressView) => void): Promise<() => void>;
  onDrivesChanged(cb: () => void): Promise<() => void>;
  onFocus(cb: () => void): Promise<() => void>;
  onDragDrop(cb: (e: DropEvent) => void): Promise<() => void>;
  onCloseRequested(cb: () => boolean): Promise<() => void>;   // cb returns true to let the window close
  pickFolder(defaultPath: string | null): Promise<string | null>;  // plugin-dialog open({directory:true, defaultPath, title:"Choose a folder"})
  notify(body: string): Promise<void>;                          // title "FileSync"; silently skipped without permission
  showWindow(): Promise<void>; closeWindow(): Promise<void>;    // closeWindow = destroy
}
export const realApi: Api;                 // invoke/listen/getCurrentWindow/getCurrentWebview; physical drop position ÷ devicePixelRatio
export const ApiContext: React.Context<Api>; export function useApi(): Api;
// ui/test/fakeApi.ts: every method is a vi.fn with a fixture-based default.
export function makeFakeApi(overrides?: Partial<Api>): Api & { emit: { compareProgress(p: ScanProgressView): void; syncProgress(p: ProgressView): void; drivesChanged(): void; focus(): void; dragDrop(e: DropEvent): void; closeRequested(): boolean } };
// theme.ts (added)
export function watchTheme(root: HTMLElement, api: Api, override?: "light" | "dark"): () => void; // matchMedia + windowLook on start and on focus
// state.ts
export type View = { name: "start" } | { name: "comparing" } | { name: "compare" } | { name: "files"; categories: Category[]; title: string } | { name: "syncing" } | { name: "done" };
export type PanelState = { path: string | null; status: { type: "empty" } | { type: "checking" } | FolderStatus; memo: DeviceView | null; recentId: string | null };
export interface AppState { view: View; panels: Sides<PanelState>; mode: Mode; compare: CompareView | null; rowsByParent: Record<string, FolderRowView[]>; expanded: string[]; progress: ProgressView | null; report: ReportView | null; banner: string | null; settingsOpen: boolean; chooser: Side | null; scan: Partial<Record<Side, number>> }
export type Action =
  | { type: "goTo"; view: View } | { type: "setBanner"; text: string | null }
  | { type: "openSettings" } | { type: "closeSettings" } | { type: "openChooser"; side: Side } | { type: "closeChooser" };
  // Later tasks add their own variants to this union.
export function reducer(s: AppState, a: Action): AppState; export const initialState: AppState;
export function sideNames(c: CompareView): Sides<string>;  // device names, for every sentence that names a side
```

**Demo mode:**
- `ui/main.tsx`: in `import.meta.env.DEV`, `?demo=<screen>` provides `demoApi` instead of `realApi`, and starts the app in that screen's state. `?theme=light|dark` forces the theme.
- **Fixtures** match the mockups:
  - **Folders:**
    - Samsung T7 (`External`): `E:\Projects\Website`, 412 GB free of 1 TB.
    - HOMENAS (`Network`): `\\HOMENAS\Backup\Website`, 2.1 TB free of 4 TB.
  - **Compare:** 1,148 new, 37 changed, 6 to remove, 8,912 the same.
  - **Folder rows:** assets, src, docs, node_modules (left out) and Loose files.
  - **Recent:** the three rows of mockup A.
- Screen tasks add their own fixtures and demo screens. For a screen not built yet, the shell shows a placeholder.

**Screenshots:**
- `scripts/shot.ps1 -Screen <name> [-Theme light|dark] [-Width 1000] [-Height 720]`:
  1. If nothing listens on 1420, starts `npx vite --port 1420`.
  2. Runs `msedge.exe --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 --window-size=W,H --screenshot=shots\<screen>-<theme>.png "http://localhost:1420/?demo=<screen>&theme=<theme>"`.
  3. Stops the vite process it started.
- Edge is at `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`.

**`App.tsx`:**
- Provides `ApiContext`, holds `useReducer(reducer, initialState)`, and renders the current view (placeholders for screens not built yet).
- On mount it runs `watchTheme` and `installNativeBehavior`, then `showWindow()` after the first paint.

- [ ] **Step 1: Write the failing tests**
  - `api.test.ts`, with `mockIPC` recording calls:
    - `realApi.setLeftOut("a", true, [""])` invokes `set_left_out` with `{ key: "a", leftOut: true, expanded: [""] }`.
    - `realApi.inspectFolder("C:\\x")` invokes `inspect_folder` with `{ path: "C:\\x" }`.
    - `realApi.startSync(true)` invokes `start_sync` with `{ confirmed: true }`.
  - `state.test.ts`:
    - `goTo` switches the view.
    - `openChooser` sets `chooser`.
    - `setBanner(null)` clears the banner.
  - `App.test.tsx`, with `makeFakeApi()`:
    - The app starts on the Start view.
    - `showWindow` is called once after the first render.
    - `windowLook` is applied to `<html>`: `data-theme` is set.
- [ ] **Step 2: Run them to make sure they fail**: `npm test` gives FAIL.
- [ ] **Step 3: Implement** everything above.
- [ ] **Step 4: Verify**
  - `npm run typecheck` and `npm test` pass.
  - `scripts/shot.ps1 -Screen start` writes `shots/start-light.png`, and reading it shows the placeholder.
  - No vite process is left running.
- [ ] **Step 5: Commit**: `ui: Api, state, app shell, demo mode and screenshot script`

---

### Task 12: Start screen

**Files:**
- Create: `ui/screens/start/{StartScreen,FolderPanel,RecentList}.tsx` and their tests
- Modify: `ui/state.ts`, `ui/lib/text.ts`, `ui/demo/fixtures.ts`, `ui/App.tsx`

**Interfaces:**
- Consumes: `Api` and `AppState` from Task 11, and Task 10's formatting, controls and icons.
- Produces:
  - `text.ts`: `panelStatusText(panel: PanelState): { title: string; hint: string | null }`.
  - The "Change folder"/"Choose folder" link dispatches `openChooser(side)`. Task 13 builds the chooser.
  - Actions: `setPanel`, `swapPanels`, `setMode`, `loadRecent`, `compareStarted`.
  - The Start view dispatches `compareStarted` and calls `api.startCompare`. Task 14 handles the outcome.

**Layout:** mockup A.
- Title "New transfer". A Settings gear button at the top right (`aria-label "Settings"`) dispatches `openSettings`.
- **Panels** "From" and "To", each with:
  - an icon by kind: `Internal` is `pc`, `External` is `drive`, `Network` is `server`;
  - the name, in the display font at 20px;
  - the path (`.path`, middle-truncated to 48 characters);
  - a used-space bar, filled `(total − free) / total`;
  - `"{free} free of {total}"` (with `fmtBytes`), or nothing without space;
  - a link button: "Change folder", or "Choose folder" when the panel is empty.
- **Swap** between the panels: `aria-label "Swap From and To"`.
- **Then:** the Segmented "Mirror / Two-way / Update", the mode sentence, and the primary button **Compare**.
- **Recent** below: heading "Recent". When there are no entries: "Folders you compare show up here."
  - Each row: icon, name, `short_path` (middle-truncated to 32) → or ↔ (Two-way), the other side, the mode label, `relativeTime`, and a remove button (`aria-label "Remove from Recent"`).

**`panelStatusText` copy** (title, then the hint where there is one):

| State | Title | Hint |
|---|---|---|
| empty | "Choose a folder" | – |
| checking, network path or memo | "Waking {SERVER or memo name}…" | – |
| checking, otherwise | "Checking…" | – |
| `notConnected` | "{memo name, or "This drive"} isn't connected." | – |
| `notFound` | "This folder can't be found." | – |
| `notAFolder` | "That's a file, not a folder." | – |
| `noAccess` | "FileSync isn't allowed to open this folder." | for a UNC path: "If it needs a password, open it in File Explorer once, then click Check again." |
| `cantReach` | "Can't reach {server}." | the same hint |
| `timedOut` | "{server or path} didn't answer within 60 seconds." | – |
| `other` | "Can't open this folder: {detail}" | – |

Unreachable panels show a "Check again" link.

**Behaviour:**
- Setting a panel path dispatches `checking`, then `inspectFolder`, then the result.
- **Compare** is enabled only when both panels are `ready`.
- **On mount:** `recentList()`.
- **Clicking a Recent row:** sets both panels from the row (a null path becomes status `unreachable/notConnected` with the memo), the mode and `recentId`, then inspects the panels that have a path. **It never calls `startCompare`.**
- **Window focus:** re-inspects both panels that have a path and aren't `checking`.
- **`drives-changed`:**
  - re-inspects panels that are not network: the status device kind isn't `network` and the path doesn't start with `\\`;
  - re-fetches Recent; a panel with `recentId` and a null path that is now located gets its path, then is inspected.
- **Drag and drop:**
  - `over` highlights the panel under the point (`document.elementFromPoint(x, y)?.closest("[data-drop-side]")`).
  - On `drop`, the first path is inspected. `notAFolder` shows "Drop a folder, not a file." under that panel for 4 s and keeps the old folder (ruling A5); otherwise the panel is set.
- **Banner:** `state.banner` shows as an error line above the panels, with a close button.

- [ ] **Step 1: Write the failing tests** (`StartScreen.test.tsx`, using `makeFakeApi`):
  - `shows panels from inspected folders`: shows "Samsung T7", "412 GB free of 1 TB" and "HOMENAS".
  - `compare is disabled until both panels are ready`.
  - `mode switch changes the sentence`.
  - `swap exchanges the panels`.
  - `recent click fills panels and mode but never compares`: `startCompare` is not called.
  - `recent entry for an unplugged drive shows not connected`: path null and memo "Samsung T7" give the text "Samsung T7 isn't connected." and a disabled Compare.
  - `remove from recent`.
  - `focus re-inspects both panels`.
  - `drives-changed re-inspects only local panels`: a UNC panel is not re-inspected.
  - `dropping a file keeps the folder`.
  - `waking text for a network check`: "Waking HOMENAS…".
  - `panelStatusText` table tests for every row above.
- [ ] **Step 2: Run them to make sure they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify**
  - `npm test` and `npm run typecheck` pass.
  - Run `scripts/shot.ps1 -Screen start` in light and dark. Read both images next to `main-screen-options.png`, option A. Fix any spacing, size or colour drift.
- [ ] **Step 5: Commit**: `ui: start screen`

---

### Task 13: Folder chooser

**Files:**
- Create: `ui/screens/start/FolderChooser.tsx` and its test
- Modify: `StartScreen.tsx`, `state.ts`, `text.ts`, `fixtures.ts`

**Interfaces:**
- Consumes: `api.listDevices`, `api.pickFolder`, and the `setPanel` action.
- Produces: `isUncPath(s: string): boolean` in `text.ts`. It is true for `\\server\share[\…]` with a non-empty server and share.

**Layout and behaviour:**
- "Change folder" or "Choose folder" opens a `Dialog` titled "Choose a folder", with a grid of tiles.
- **Each device tile:** icon, name, then `"{free} free"`, or "Network" when there is no space, plus `root` in small text.
- **Clicking a tile** calls `pickFolder(root)`. A chosen path sets the panel and closes the dialog. Cancel leaves the dialog open.
- **Tile "Type a network path…":** opens an inline input (placeholder `\\server\share\folder`) and a button "Use this folder".
  - An invalid path shows "Type a path that starts with \\, such as \\HOMENAS\Backup."
  - A valid path sets the panel.
- **Tile "Browse…":** calls `pickFolder(null)`.
- `drives-changed` while the dialog is open re-fetches the tiles.

- [ ] **Step 1: Write the failing tests**
  - `isUncPath` table:

    | Input | Result |
    |---|---|
    | `\\a\b` | true |
    | `\\a\b\c` | true |
    | `\\a` | false |
    | `C:\x` | false |
    | `\\\b` | false |
  - `tiles show free space or Network`.
  - `picking a tile opens the picker at its root and sets the panel`.
  - `cancelled picker keeps the dialog open`.
  - `invalid network path shows the hint`.
  - `browse opens the picker without a default`.
  - `tiles refresh on drives-changed`.
- [ ] **Step 2: Run them to make sure they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify**: run `npm test`, and the screenshot `-Screen chooser` in light and dark. The chooser has no mockup, so check it against the tokens and the mockup B tiles.
- [ ] **Step 5: Commit**: `ui: folder chooser`

---

### Task 14: Compare screen: scanning, totals, warnings, bottom bar, Sync

**Files:**
- Create: `ui/screens/compare/{Scanning,CompareScreen,Totals,Warnings,BottomBar}.tsx` and their tests
- Modify: `state.ts`, `text.ts`, `fixtures.ts`, `App.tsx`

**Interfaces:**
- Consumes: `CompareOutcome`, `ReviewView`, `GuardView`, `SyncOutcome` and `ScanProgressView`.
- Produces, in `text.ts`:
  - `totalsLabels(mode)`;
  - `warningText(w: WarningView, names: Sides<string>, mode: Mode): { strong: string; rest: string; files: string }`;
  - `infoLines(review, names)`;
  - `bottomBarText(view: CompareView): { text: string; canSync: boolean }`;
  - `confirmText(g: LargeRemoval guard, names)`;
  - `scanLine(name: string, entries: number | undefined, network: boolean): string`.
- Produces actions: `compared`, `compareFailed`, `reviewUpdated`, `syncStarted`, `syncOutcome`.
- The Files view (Task 16) opens with `{ name: "files", categories, title }`.

**Comparing view:**
- Header: "{left} → {right}".
- One line per side from `scanLine`:
  - no event yet: "Waking {name}…" (network) or "Starting…";
  - otherwise: "Scanning {name}… {fmtCount(n)} items".
- A secondary button "Cancel" calls `cancelCompare`.

**Outcomes:**

| Outcome | What happens |
|---|---|
| `compared` | The compare view. |
| `cancelled` | Back to Start. |
| `overlap` | Start, with the banner "These folders overlap: one is inside the other. Pick two separate folders." |
| `unreachable{side, detail}` | Start, with that panel set to `unreachable/other{detail}`. |

**Compare view, following the mockup:**
- **Header:** a back arrow (`aria-label "Back"`, goes to Start), "{left name} {left path} → {right name} {right path}", and a mode chip.
- **Totals tiles** (`totalsLabels`):
  - One-way modes: "New files to copy", "Changed files to replace", "Files to remove", "Already the same".
  - Two-way: "New files to copy across", "Changed files to copy across", "Files to remove", "Already the same", plus a fifth tile, "Conflicts to choose".
  - Each count uses `fmtCount`.
- **Warning box:** amber, one entry per warning, each with a **Review** button that opens Files with these categories:

  | Warning | Categories | File list title |
  |---|---|---|
  | `removes` | `["remove"]` | "Files to remove" |
  | `replacesNewer` | `["replacesNewer"]` | "Newer files to replace" |
  | `conflicts` | `["conflict"]` | "Conflicts" |

  **`warningText`:**
  - `removes`, Mirror or Update:
    - strong: "{plural(n,"file","files")} will be removed from {target}"
    - rest: " because they're no longer on {source}. You can restore them for 30 days."
  - `removes`, Two-way:
    - rest: " because they were removed from {other} since the last sync. You can restore them for 30 days."
  - `replacesNewer`:
    - strong: "{N files} on {right} {is|are} newer"
    - rest: " and will be replaced. You can restore the old versions for 30 days."
  - `conflicts`:
    - strong: "{plural(n,"conflict","conflicts")}"
    - rest: ": changed on both sides. They're left alone unless you choose what to keep."
  - files: the `first` paths joined with ", ", plus " and {n − first.length} more" when there are more.
- **Information lines** (not amber), each with **Review**:
  - When `deletedOnRight > 0`: "{N files} deleted on {right} since last time won't be copied again." Review opens `["deletedOnRight"]`, titled "Deleted on {right}".
  - When `skipped.length > 0`: "{plural(k,"item","items")} can't be synced and will be skipped." Review opens `["skipped"]`, titled "Skipped items".
- **Bottom bar** (`bottomBarText`). The first guard that applies wins.

  | Condition | Text | Sync |
  |---|---|---|
  | `emptySourceMirror` | "{left}'s folder is empty, so mirroring it would remove every file from {right}. Check you picked the right folder." | off |
  | `notEnoughSpace{side,need,free}` | "Needs {need} on {name}, which has only {free} free. Free up space or leave some folders out." | off |
  | nothing to do (all totals 0 apart from same, and conflicts 0) | "Everything is already the same." | off |
  | Two-way | "Will copy {writeBytes.left} to {left} and {writeBytes.right} to {right}." | on |
  | writeBytes.right > 0 | "Will copy {X} to {right}, which has {free} free." (no ", which has … free" when free is unknown) | on |
  | otherwise | "Will remove {N files} from {right}." | on |

  The buttons are "Compare again" (secondary; reruns `startCompare` with the compare's side paths and mode) and **Sync** (primary).
- **Sync:**
  - If the guards include `largeRemoval`, first open a `Dialog`:
    - title "Remove {N files} from {name}?"
    - body "That's {round(count/of*100)}% of the files there. They go to the restore folder and can be restored for 30 days."
    - buttons "Remove and sync" and "Cancel".
  - Then call `startSync(confirmed)` and switch to the `syncing` view.
  - **`syncOutcome` handling:**

    | Outcome | What happens |
    |---|---|
    | `done` | The `done` view. |
    | `blocked` | Back to Compare; the bottom bar shows the guard. |
    | `needsConfirmation` | Back to Compare with the dialog open. |
    | `folderGone{side}` | Compare, with the banner "{name} can't be found any more. Reconnect it, then compare again." |
    | `folderChanged{side}` | Compare, with the banner "The {From/To} folder is now on a different drive. Compare again." |
    | `cancelledBeforeStart` | Back to Compare. |

- [ ] **Step 1: Write the failing tests**
  - `text.test.ts`:
    - the `warningText` cases with the mockup numbers: 6 files, first 3, giving "… and 3 more";
    - every `bottomBarText` row, including "Will copy 18.3 GB to HOMENAS, which has 2.1 TB free.";
    - `confirmText`;
    - `scanLine`.
  - `CompareScreen.test.tsx`:
    - `renders mockup totals`: 1,148 / 37 / 6 / 8,912 and the warning text.
    - `two-way shows five tiles with across labels`.
    - `review opens the file list filtered`.
    - `large removal asks before syncing`: confirming calls `startSync(true)`.
    - `not enough space disables sync`.
    - `nothing to do disables sync`.
    - `folder gone returns to compare with message`.
    - `compare again reruns the compare`.
  - `Scanning.test.tsx`:
    - `shows waking then counts`.
    - `cancel calls cancelCompare and returns to start`.
- [ ] **Step 2: Run them to make sure they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify**: run `npm test`, then `-Screen compare` in light and dark, next to `compare-and-progress.png` (top half). Fix any drift.
- [ ] **Step 5: Commit**: `ui: compare screen`

---

### Task 15: Folder tree on the compare screen

**Files:**
- Create: `ui/screens/compare/FolderTree.tsx` and its test
- Modify: `CompareScreen.tsx`, `state.ts`, `text.ts`, `fixtures.ts`

**Interfaces:**
- Consumes:
  - `api.folderRows`, `setLeftOut`, `setLooseFiles` and `settingsAdd`;
  - `state.rowsByParent` and `state.expanded`;
  - the `reviewUpdated` action, which also replaces `rowsByParent` for every returned `RowsUnder`.
- Produces, in `text.ts`:
  - `rowDescription(row: FolderRowView, alwaysLeftOut: boolean): string`;
  - `settingsErrorText(e: SettingsError): string`. Task 18 also uses it.

**Layout and behaviour:**
- **Heading:** "Folders", with the hint "Untick a folder to leave it out". On the right are the links "Show unchanged" (a toggle) and "Show all files" (opens Files with `[]` and the title "All files").
- **Rows,** as in the mockup grid: checkbox, chevron (only when `hasSubfolders`), folder icon, name (the last path segment; the loose row is "Loose files"), description, size bar (`transferBytes / max(transferBytes of siblings)`), and size (`fmtBytes(transferBytes)`).
- **Children** are indented 24px per level.
- **Expanding** loads `folderRows(path)` into `rowsByParent[path]` and adds the path to `expanded`.
- **Ticking:**
  - A folder row calls `setLeftOut(key, !checked, expanded)`.
  - A loose row calls `setLooseFiles(parentPath, checked, expanded)`.
- **Rows under an unticked ancestor** render unticked and **disabled**.
- **An unticked, non-loose row** shows the link "Always leave out". It calls `settingsAdd(name)`:
  - `saved`: the row's description becomes "Always left out", and the link is hidden.
  - `rejected`: the `settingsErrorText` (defined in this task, below) shows inline.
- **Hidden by default:** rows with `new + changed + remove + conflicts == 0` that are not left out. "Show unchanged" shows them.
- **Keyboard:**
  - Rows are focusable, with roving tabindex.
  - Space ticks or unticks.
  - Right expands and Left collapses.
  - Up and Down move between rows.

**`settingsErrorText`:**

| Error | Text |
|---|---|
| empty | "Type a name." |
| isPath | "Use a name, not a path, such as node_modules." |
| everythingWildcard | "That would leave out everything." |
| badCharacter | "Names can't contain < > : \" \| ?" |
| tooLong | "That name is too long." |
| duplicate | "That name is already in the list." |
| couldNotSave | "Couldn't save the setting: {detail}" |

**`rowDescription`:**
- Left out: "Always left out" when `alwaysLeftOut`, otherwise "Left out this time".
- Otherwise the non-zero parts of "{fmtCount(new)} new", "{n} changed", "{n} to remove" and "{n} conflicts" (singular "1 conflict"), joined with ", ".
- With no parts: "No changes".

- [ ] **Step 1: Write the failing tests**
  - `rowDescription`:
    - `1102/12/2/0` gives "1,102 new, 12 changed, 2 to remove";
    - all zeros gives "No changes";
    - left out gives "Left out this time";
    - always left out gives "Always left out";
    - 1 conflict gives "1 conflict".
  - `settingsErrorText`: every row of the table.
  - `FolderTree.test.tsx`:
    - `untick calls setLeftOut with expanded`.
    - `loose files row calls setLooseFiles`.
    - `expand loads child rows`.
    - `children of a left-out folder are disabled`.
    - `always leave out adds the name and relabels`.
    - `unchanged rows hidden until toggled`.
    - `space toggles and arrows expand`.
- [ ] **Step 2: Run them to make sure they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify**: run `npm test`, then the `compare` screenshot in light and dark. The folder list must match the mockup.
- [ ] **Step 5: Commit**: `ui: folder tree with leave-out`

---

### Task 16: Full file list

**Files:**
- Create: `ui/screens/files/FileList.tsx` and its test
- Modify: `text.ts`, `state.ts`, `fixtures.ts`, `demoApi.ts` (a 100,000-row `queryItems` generated on demand), `App.tsx`

**Interfaces:**
- Consumes:
  - `api.queryItems`, `setLeftOut`, `setOptedIn` and `setResolution`;
  - `@tanstack/react-virtual`'s `useVirtualizer`;
  - the `View` `{ name: "files", categories, title }`.
- Produces: `actionLabel(row: ItemRowView, names: Sides<string>): string` in `text.ts`.

**Layout:**
- **Header:** a back arrow (to Compare), the title, and "{fmtCount(total)} items".
- **Filter chips,** shown only when they apply:

  | Chip | Categories |
  |---|---|
  | Changes | `[]` |
  | New | `["new"]` |
  | Changed | `["changed","replacesNewer"]` |
  | Remove | `["remove"]` |
  | Conflicts | `["conflict"]` (Two-way only) |
  | Deleted on {right} | `["deletedOnRight"]` (when `deletedOnRight > 0`) |
  | Left alone | `["leftAlone"]` |
  | Skipped | `["skipped"]` |
  | Same | `["same"]` |

  The view's preset `categories` selects the matching chip.
- **Search box:** placeholder "Search by name", debounced 200 ms.
- **Columns:** checkbox, Name, Folder, Action (icon + `actionLabel`), Size, "Modified on {left}", "Modified on {right}". Times use `fmtTime`.
- **Rows** are 36px, virtualized with overscan 10.
- **Fetching:** pages of 200, fetched when a row in an unloaded page becomes visible. The pages are cached in a `Map<number, ItemRowView[]>`.
- **Changing a filter or the search** clears the cache and fetches page 0.
- **Ticking:**

  | Row | Call |
  |---|---|
  | `deletedOnRight` | `setOptedIn(key, checked)` |
  | `skipped` | no checkbox |
  | anything else | `setLeftOut(key, !checked)` |

  After a tick, the cache is cleared and the visible pages are fetched again. The `reviewUpdated` action keeps the Compare screen current.
- **Conflict rows** (`note.type === "conflict"`, Two-way) get a `Menu` "Choose" with these items:
  - "Keep {left}'s", "Keep {right}'s" and "Keep both", which call `setResolution(key, "keepLeft" | "keepRight" | "keepBoth")`;
  - "Leave alone", which calls `setResolution(key, null)`.

  `kindMismatch` conflicts have no menu. They show "File on one side, folder on the other".
- **No rows:** "No files match."

**`actionLabel`:**

| Row | Label |
|---|---|
| not `included` (and not `deletedOnRight`) | "Left out" |
| `copy{to}` | "Copy to {name}" |
| `replace{on}` | "Replace on {name}" |
| `remove{from}` | "Remove from {name}" |
| `renameCase{on}` | "Rename on {name}" |
| `keepBoth` | "Keep both" |
| `nothing` + category `conflict` with a resolution | "Conflict, keep {left}'s" (or {right}'s) |
| `nothing` + `conflict` | "Conflict" |
| `nothing` + note `newerOnRight` | "Newer on {right}" |
| `nothing` + `deletedOnRight` | "Deleted on {right}" |
| `nothing` + `skipped` | "Skipped: link", "Skipped: name differs only in case", or "Skipped: can't be read" |
| `nothing` + `same` | "Same" |
| anything else | "Left alone" |

- [ ] **Step 1: Write the failing tests**
  - `actionLabel`: one case per row of the table.
  - `FileList.test.tsx`, with the virtualizer given `initialRect: { width: 1000, height: 600 }`:
    - `only visible pages are fetched`:
      - The total is 100,000. After the first render, only `offset 0` has been requested, and fewer than 60 rows are in the DOM.
      - Scrolling to row 50,000 requests offset 50,000, rounded down to the page, and fewer than 60 rows are rendered.
    - `filter chip sets categories and refetches`.
    - `search is debounced`: two keystrokes within 200 ms give one query.
    - `untick calls setLeftOut and refetches`.
    - `deleted-on-right tick opts in`.
    - `conflict menu resolves`.
    - `kind mismatch has no menu`.
    - `preset categories select the chip`.
- [ ] **Step 2: Run them to make sure they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify**
  - `npm test` passes.
  - Run `-Screen files` in light and dark.
  - In `npm run dev` with `?demo=files`, scroll the 100,000 rows: they must not stutter.
- [ ] **Step 5: Commit**: `ui: full file list`

---

### Task 17: Syncing and Done screens

**Files:**
- Create: `ui/lib/rate.ts`, `ui/screens/sync/{SyncScreen,DoneScreen}.tsx` and their tests
- Modify: `text.ts`, `state.ts`, `fixtures.ts`, `App.tsx`

**Interfaces:**
- Consumes:
  - `api.onSyncProgress`, `pauseSync`, `resumeSync`, `cancelSync`, `retrySyncNow`, `openLog`, `openRestoreFolder`, `notify`, `onCloseRequested` and `closeWindow`;
  - `ProgressView` and `ReportView`.
- Produces:

```ts
export class RateMeter { constructor(windowMs?: number /* 5000 */); add(bytesDone: number, atMs: number): void; rate(): number /* bytes/s, 0 until 2 s of samples */; secondsLeft(remaining: number): number /* Infinity when rate is 0 */ }
// text.ts
export function syncHeading(mode: Mode, state: RunStateView, names: Sides<string>): string;
export function doneLine(report: ReportView, names: Sides<string>): string;
export function problemLines(problems: ProblemView[]): { text: string; paths: string[] }[];   // grouped by kind, plan order
```

**Syncing view:**
- **Heading** (`syncHeading`):

  | State | Heading |
  |---|---|
  | `connecting` | "Connecting to {right}…" (Two-way: "Connecting…") |
  | `running`, Mirror or Update | "Copying to {right}" |
  | `running`, Two-way | "Syncing {left} and {right}" |
  | `paused` | "Paused" |
  | `waiting{side}` | "Lost connection to {name}" |
  | `finished` | "Finishing…" |

- **Body:**
  - an 8px progress bar (`bytesDone / bytesTotal`; by ops when the bytes total is 0);
  - stats: "**{fmtBytes(done)}** of {fmtBytes(total)}", "**{fmtBytes(rate)}/s**", and `fmtDuration(secondsLeft)`. Paused shows "Paused" in place of the time left;
  - the current path in `.pnow`, with ellipsis.
- **Waiting state:** the text "Lost connection to {name}. Waiting for it to come back…", with buttons "Retry" (`retrySyncNow`) and "Cancel".
- **Otherwise:** "Pause"/"Resume" and "Cancel". After Cancel, the label is "Stopping…" and the buttons are disabled.
- **Closing the window while syncing:**
  - `onCloseRequested` returns false and opens a `Dialog`:
    - title "Stop the sync and close?"
    - body "Files already copied stay. The file being copied now is left as it was."
    - buttons "Stop and close" and "Keep syncing".
  - "Stop and close" calls `cancelSync`. Once `startSync` resolves, it calls `closeWindow()`.
  - When no sync is running, the window closes normally (return true).

**Done view:**
- **`doneLine`:**
  - The parts, in order, are copied, replaced, renamed, removed and empty folders removed:

    | Part | Text |
    |---|---|
    | copied | "{N files} copied" |
    | replaced | "{n} replaced" |
    | renamed | "{n} renamed" |
    | removed | "{n} removed" |
    | empty folders removed | "{n} empty folder(s) removed" |

  - Only non-zero parts are shown. The first part carries the noun ("files" or "file"); the others are bare counts. Parts are joined with ", ".
  - The removed part ends " (restorable for 30 days)". If nothing was removed but something was replaced, the replaced part ends " (old versions restorable for 30 days)".
  - By end:

    | End | Line |
    |---|---|
    | Completed | "Done. {parts}." / "Done. Nothing needed copying." |
    | Cancelled | "Cancelled. {parts} before you stopped." / "Cancelled before anything was copied." |
    | DiskFull{side} | "Stopped: {name} is full. {parts}." / "Stopped: {name} is full." |

- **`problemLines`:** grouped by kind, singular when n = 1.

  | Kind | Line |
  |---|---|
  | inUse | "{n} files were skipped because another program is using them" ("1 file was skipped because another program is using it") |
  | accessDenied | "{n} files were skipped because access was denied" |
  | sourceChanged | "{n} files were skipped because they changed during the sync. Compare again to copy them." |
  | verifyFailed | "{n} files were skipped because the copy didn't match the original" |
  | notEmpty | "{n} folders weren't removed because they still hold files" |
  | inTheWay | "{n} items were skipped because something with the same name is in the way" |
  | diskFull | "{n} files were skipped because the disk is full" |
  | other | "{n} files were skipped because of an error" |

  Each group lists its first 5 paths (with `\`) and a "Show all" toggle. The `detail` is the title text of each path.
- **`stateError`:** "FileSync couldn't save what was synced, so the next compare may show some of these changes again."
- **Buttons:**
  - "Open log", when `hasLog`;
  - per restore side: "Open restore folder", or "Open restore folder on {name}" when there are two sides;
  - "New transfer" (primary): back to Start with the same panels, inspected again.
- **Notification:** when the Done view mounts and `document.hasFocus()` is false, call `notify(doneLine)`.

- [ ] **Step 1: Write the failing tests**
  - `rate.test.ts`:
    - `rate is 0 until 2 s of samples`;
    - `steady 112 MB/s`: samples every 100 ms at 11.2 MB per step give a rate within 1% of 112,000,000;
    - `secondsLeft uses the rate`.
  - `text.test.ts`:
    - `syncHeading` for every row;
    - `doneLine`:
      - `{copied: 1185, removed: 6}` gives "Done. 1,185 files copied, 6 removed (restorable for 30 days).";
      - `{copied: 2, replaced: 1}` gives "Done. 2 files copied, 1 replaced (old versions restorable for 30 days).";
      - all zero gives "Done. Nothing needed copying.";
      - Cancelled with 410 copied gives "Cancelled. 410 files copied before you stopped.";
      - DiskFull right with 410 copied gives "Stopped: HOMENAS is full. 410 files copied.";
      - 1 copied gives "Done. 1 file copied.".
    - `problemLines`: three inUse problems give "3 files were skipped because another program is using them", and one gives the singular form.
  - `SyncScreen.test.tsx`:
    - `shows progress stats`.
    - `pause toggles to resume`.
    - `lost connection shows retry`.
    - `cancel shows stopping`.
    - `close while syncing asks first`: Stop and close calls `cancelSync`, then `closeWindow` after `startSync` resolves.
  - `DoneScreen.test.tsx`:
    - `shows line, problems and buttons`.
    - `two restore sides name their devices`.
    - `notifies when unfocused`.
    - `new transfer goes to start keeping panels`.
- [ ] **Step 2: Run them to make sure they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify**: run `npm test`, then `-Screen syncing` and `-Screen done` in light and dark, next to `compare-and-progress.png` (bottom half).
- [ ] **Step 5: Commit**: `ui: syncing and done screens`

---

### Task 18: Settings dialog

**Files:**
- Create: `ui/screens/settings/SettingsDialog.tsx` and its test
- Modify: `text.ts`, `App.tsx`, `fixtures.ts`

**Interfaces:**
- Consumes:
  - `api.settingsGet`, `settingsAdd`, `settingsRemove` and `appVersion`;
  - `state.settingsOpen`, through the `openSettings` and `closeSettings` actions.
- Consumes: `settingsErrorText(e: SettingsError)` from Task 15.

**Layout and behaviour:**
- A `Dialog` titled "Settings".
- **Section "Always leave out":** "Folders and files with these names are skipped in every transfer. Use * as a wildcard."
  - The user's names, each with a remove button (`aria-label "Remove {name}"`).
  - An input (placeholder "Name, such as node_modules") with the button "Add". Enter adds too.
  - A rejected name shows `settingsErrorText` under the input, and the input keeps its text.
  - "Changes apply the next time you compare."
  - A disclosure "Show built-in names" lists `builtIn`, muted.
- **Footer:** "FileSync {version}".

- [ ] **Step 1: Write the failing tests**
  - `SettingsDialog.test.tsx`:
    - `lists names and removes one`.
    - `adds with enter`.
    - `rejected name shows message and keeps text`.
    - `built-in names behind a disclosure`.
    - `shows version`.
- [ ] **Step 2: Run them to make sure they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify**: run `npm test`, then `-Screen settings` in light and dark.
- [ ] **Step 5: Commit**: `ui: settings dialog`

---

### Task 19: Installer, README, manual-pass checklist, final checks

**Files:**
- Create: `README.md`
- Modify: `docs/superpowers/notes/2026-12-manual-pass.md`, `crates/app/tauri.conf.json` (only if the build needs it)

**Interfaces:**
- Consumes: everything.
- Produces: the installer `target/release/bundle/nsis/FileSync_0.1.0_x64-setup.exe`.

- [ ] **Step 1: Full verification**
  - Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run typecheck`, `npm test` and `npm run build`.
  - Expected: everything PASSES, and `git status` shows no changes under `ui/bindings`.
- [ ] **Step 2: Screenshot pass**
  - For every demo screen (start, chooser, comparing, compare, files, syncing, done, settings), in light and dark, run `scripts/shot.ps1` and read the image.
  - Fix anything that differs from the mockups or looks broken in dark mode: contrast, borders, the accent on dark.
- [ ] **Step 3: Build the installer**
  - Run `npm run tauri build`. It produces the NSIS installer above.
  - **Do not run the installer.** Installing is the owner's call.
  - Record its size in the report.
- [ ] **Step 4: README.md**
  - What the app is.
  - Requirements: Rust, Node, and the WebView2 that Windows 11 already has.
  - `npm ci`, `npm run tauri dev`, the tests, `npm run tauri build`, and where the installer lands.
  - The `filesync` command-line tool (`cargo run -p filesync-cli -- --help`).
  - Where data lives (`%LOCALAPPDATA%\FileSync`: `pairs`, `logs`, `recent.json`, `settings.json`).
  - The restore folder.
  - Demo mode and `scripts/shot.ps1`.
- [ ] **Step 5: Manual-pass checklist**
  - Add an "App checks (pending owner)" table to `2026-12-manual-pass.md`, with these checks:
    - **A1.** Mica on Windows 11, and dark mode follows Windows.
    - **A2.** The accent colour follows a change in Windows Settings once the window regains focus.
    - **A3.** Plugging the SSD in or out updates its panel within 2 s.
    - **A4.** A NAS with sleeping disks shows "Waking HOMENAS…", then becomes ready.
    - **A5.** Dragging a folder from File Explorer onto each panel.
    - **A6.** A Recent pair after the SSD's drive letter changed.
    - **A7.** Pause, swap the SSD for another with the same letter, resume: the sync waits and writes nothing to the other SSD.
    - **A8.** The taskbar button shows progress, and turns yellow while paused or waiting.
    - **A9.** A notification appears when the window isn't focused at the end.
    - **A10.** The whole flow works with the keyboard only.
    - **A11.** Closing the window during a sync asks first.
    - **A12.** The installer installs per user, and the app starts from the Start menu.
- [ ] **Step 6: Commit**: `app: installer build, README and app manual-pass checklist`

---

## Out of scope (still parked)

These stay parked in `2026-12-engine-decisions.md`:
- **Engine edges:** the NTFS case table, folder attributes, `inside_clash` cost, `set_attributes` repair, nested case renames, and the run-folder claim bypassing the `Fs` seam.
- **CLI polish items.**
- **Thin-test and tidy-up items.**
- **Windows edge items.**
- **Re-checking identity before each op.** Task 1 covers pause/resume and reconnects; a swap without a pause or a lost connection is caught when an op fails, and everything still lands in restore folders.
