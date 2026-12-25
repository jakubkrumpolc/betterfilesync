# FileSync

FileSync is a Windows desktop app that compares two folders and syncs them: a folder on this PC, an external drive or a network share such as a NAS. You see what will happen first, and nothing is copied until you press Sync.

It has three modes:

- **Mirror**: the right side becomes an exact copy of the left.
- **Update**: new and newer files are copied to the right. No files are removed. This is the app's default.
- **Two-way**: changes on either side are copied to the other, and what was deleted on one side is removed from the other. A file that changed on both sides is a conflict: FileSync leaves it alone until you choose what to keep.

Files that were moved or renamed on the left since the last sync are moved on the right instead of being copied again; in Two-way this works in both directions. You can turn this off in Settings, and you can have every copy read back and checked.

Windows 11 is the main target. Windows 10 22H2 is also targeted, with a plain window background.

## Requirements

- Windows.
- [Rust](https://rustup.rs) stable with the MSVC toolchain (developed with 1.100).
- [Node.js](https://nodejs.org) and npm (developed with Node 26 and npm 11).
- The WebView2 runtime, which Windows 11 already has.

## Run it

```powershell
npm ci
npm run tauri dev
```

This uses your real data folder (see below). To keep test runs out of it, set `FILESYNC_DATA_DIR` to another folder first.

## Tests

```powershell
cargo test --workspace
npm run typecheck
npm test
```

`cargo test -p filesync-app` also writes the TypeScript bindings in `ui/bindings`. They are committed and never edited by hand.

If Cargo reports a missing `dist` folder, run `npm run build` once.

## Build the installer

```powershell
npm run tauri build
```

The installer lands in `target\release\bundle\nsis\FileSync_0.3.0_x64-setup.exe`. It installs for the current user only, by default into `%LOCALAPPDATA%\FileSync`, and isn't signed. The first build downloads NSIS, the installer builder.

## Command-line tool

`filesync` runs the same engine without the window:

```powershell
cargo run -p filesync-cli -- --help
cargo run -p filesync-cli -- compare D:\From E:\To
cargo run -p filesync-cli -- sync D:\From E:\To --mode update
```

Unlike the app, it defaults to `--mode mirror`, which removes files from the right side that aren't on the left. It also ignores the app's "Always leave out" names in `settings.json`; pass names with `--always-leave-out` instead. `cargo run -p filesync-cli -- sync --help` lists the other options.

## Where data lives

The app and the command-line tool keep their data in `FILESYNC_DATA_DIR` if it is set, and otherwise in `%LOCALAPPDATA%\FileSync`:

| Name | What it holds |
|---|---|
| `pairs\` | What each pair of folders looked like after the last Update or Two-way sync |
| `logs\` | One log per sync |
| `history.json` | The app's History: the last 500 syncs done with the app |
| `recent.json` | The app's Recent list |
| `settings.json` | The app's settings, such as the theme and the "Always leave out" names |

Unless you chose another folder, the installed program sits in `%LOCALAPPDATA%\FileSync` too. Uninstalling leaves the data above in place. The window's browser component (WebView2) keeps its own cache in `%LOCALAPPDATA%\com.filesync.desktop`.

## The restore folder

A sync never deletes or overwrites a file outright. The old version is first moved into a hidden folder named `.filesync-restore` at the top of the folder being changed (in Two-way, each side has its own):

```
.filesync-restore\<date and time of the sync>\<original path>
```

To get a file back, show hidden items in File Explorer and copy it out. When a sync replaced or removed something, **Open restore folder** takes you there afterwards.

Versions are kept for 30 days. Older ones are deleted at the start of the next sync into that folder; nothing runs in the background. The restore folder is never compared or synced.

## Demo mode

Demo mode shows the real screens with made-up data, without touching any folder. It exists in development builds only.

```powershell
npm run dev
```

Then open `http://localhost:1420/?demo=<screen>` in a browser, where `<screen>` is `start`, `chooser`, `comparing`, `compare`, `mixed` (the compare with a subfolder left out), `moved` (with moved files), `files`, `syncing`, `done`, `history` or `settings`. Add `&theme=light` or `&theme=dark` to force a theme.

`scripts\shot.ps1` saves a screenshot of a demo screen, using headless Microsoft Edge, to `shots\<screen>-<theme>.png`:

```powershell
scripts\shot.ps1 -Screen compare -Theme dark
```
