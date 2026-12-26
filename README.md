# <img src="crates/app/icons/128x128@2x.png" width="36" alt=""> FastFileSync

FastFileSync is a Windows desktop app that compares two folders and syncs them: a folder on this PC, an external drive or a network share such as a NAS. You see what will happen first, and nothing is copied until you press Sync.

It has three modes:

- **Mirror**: the right side becomes an exact copy of the left.
- **Update**: new and newer files are copied to the right. No files are removed. This is the app's default.
- **Two-way**: changes on either side are copied to the other, and what was deleted on one side is removed from the other. A file that changed on both sides is a conflict: FastFileSync leaves it alone until you choose what to keep.

Files that were moved or renamed on the left since the last sync are moved on the right instead of being copied again; in Two-way this works in both directions. You can turn this off in Settings.

Two choices sit on the start screen, for each pair of folders:

- **Old versions**: *Keep 30 days* puts replaced and removed files into a [restore folder](#the-restore-folder). *Overwrite* deletes them for good and needs less space (a NAS with a recycle bin of its own may still keep them). FastFileSync says how many files that is before you sync, and a new pair always starts with keeping them.
- **After copying**: *Quick check* looks at the size and date of each copy. *Check every file* reads each copy back and compares it with the original.

**Compare again** in Recent compares a pair at once, with the choices you made last time.

More than one transfer, or none by hand:

- **Queue**: *Add to queue* on the compare screen, then *Start queue* on the start screen. The transfers run one after another, each doing exactly what its compare screen said. The queue is empty after the app is closed.
- **Schedules**: *Schedule* on the start screen has the two folders synced on chosen days at a set time, while you are signed in. Windows' Task Scheduler starts FastFileSync on the taskbar for it, and the app closes itself afterwards. Old versions are always kept, conflicts wait for you, and nothing runs if many files would be removed or a folder is on another drive. The start screen tells you when one didn't run.
- **Drives**: how full and how healthy each drive is, and a speed test when you ask for one. The test writes up to 1 GB and deletes it again. Many USB drives say little about their health.

The compare screen says how long a transfer will take if the last one between the same drives was similar. *Test the speed when comparing* in Settings gives an estimate for new ones too, by writing test files to the destination and deleting them.

Windows 11 is the main target. Windows 10 22H2 is also targeted, with a plain window background.

## Install it

Download the newest `FastFileSync_…_x64-setup.exe` from [Releases](https://github.com/jakubkrumpolc/betterfilesync/releases/latest) and run it. Windows may warn about an unknown publisher, as the installer has no paid certificate.

After that, FastFileSync says when there is a new version and installs it when you click **Update and restart**. It asks GitHub when it opens, and sends nothing about you or your folders. You can switch this off in Settings. Every update is checked against a signature before it is installed.

Up to 0.3.0 the app was called FileSync. FastFileSync takes over its settings, Recent list and History when it first opens, so close FileSync before that and uninstall it after. What FileSync does later doesn't come along.

## To build it you need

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

The installer lands in `target\release\bundle\nsis`. It installs for the current user only, by default into `%LOCALAPPDATA%\FastFileSync`. The first build downloads NSIS, the installer builder. At the end it says that a signing key is missing: only a release needs one.

## Make a release

1. Raise the version in `package.json`, `crates\app\tauri.conf.json` and the three `Cargo.toml` files, and add what's new to `ui\lib\releases.ts`.
2. Merge into `main` and push.
3. `npm run release` builds the signed installer. Try it.
4. `npm run release -- --publish` puts it on GitHub. From then on, installed copies offer it.

The signing key is `%USERPROFILE%\.tauri\fastfilesync.key`. Keep a backup of it somewhere safe, and never share it: without it, installed copies can't be updated any more.

`node scripts\icons.mjs` makes the icon files from the drawings in `crates\app\icons`.

## Command-line tool

`filesync` runs the same engine without the window:

```powershell
cargo run -p filesync-cli -- --help
cargo run -p filesync-cli -- compare D:\From E:\To
cargo run -p filesync-cli -- sync D:\From E:\To --mode update
```

Unlike the app, it defaults to `--mode mirror`, which removes files from the right side that aren't on the left. It also ignores the app's "Always leave out" names in `settings.json`; pass names with `--always-leave-out` instead. `cargo run -p filesync-cli -- sync --help` lists the other options, such as `--overwrite`.

## Where data lives

The app and the command-line tool keep their data in `FILESYNC_DATA_DIR` if it is set, and otherwise in `%LOCALAPPDATA%\FastFileSync`:

| Name | What it holds |
|---|---|
| `pairs\` | What each pair of folders looked like after the last Update or Two-way sync |
| `logs\` | One log per sync |
| `history.json` | The app's History: the last 500 syncs done with the app |
| `recent.json` | The app's Recent list |
| `settings.json` | The app's settings, such as the theme and the "Always leave out" names |
| `taken-over` | Says that the data of FileSync, the app's old name, has been brought over |
| `last-update-check` | When the app last found that there was no new version |

Unless you chose another folder, the installed program sits in `%LOCALAPPDATA%\FastFileSync` too. Uninstalling leaves the data above in place. The window's browser component (WebView2) keeps its own cache in `%LOCALAPPDATA%\com.fastfilesync.desktop`.

## The restore folder

Unless you choose *Overwrite*, a sync never deletes or overwrites a file outright. The old version is first moved into a hidden folder named `.filesync-restore` at the top of the folder being changed (in Two-way, each side has its own):

```
.filesync-restore\<date and time of the sync>\<original path>
```

To get a file back, show hidden items in File Explorer and copy it out. When a sync replaced or removed something, **Open restore folder** takes you there afterwards.

Versions are kept for 30 days. Older ones are deleted at the start of the next sync into that folder; nothing runs in the background. The restore folder is never compared or synced.

With *Overwrite*, a new version is still written in full before it takes the old one's place, so a transfer that breaks off leaves the old or the new file, not half of one. If the power fails at the very moment a file changes places, a drive without a journal (FAT32, exFAT) can lose that one file; the original is still on the other side.

A file on the destination that changed after the comparison is left as it is, with either setting: you agreed to replace or remove the old one, not somebody's new work. The transfer reports it as skipped. A file that wasn't there at the comparison goes into the restore folder, even with *Overwrite*. And if another drive gets the letter of the one you chose *Overwrite* for, old versions are kept again.

## Demo mode

Demo mode shows the real screens with made-up data, without touching any folder. It exists in development builds only.

```powershell
npm run dev
```

Then open `http://localhost:1420/?demo=<screen>` in a browser, where `<screen>` is `start`, `chooser`, `comparing`, `compare`, `mixed` (the compare with a subfolder left out), `overwrite` (without old versions), `moved` (with moved files), `files`, `syncing`, `done`, `history` or `settings`. Add `&update` to show that a new version is there. Add `&theme=light` or `&theme=dark` to force a theme.

`scripts\shot.ps1` saves a screenshot of a demo screen, using headless Microsoft Edge, to `shots\<screen>-<theme>.png`:

```powershell
scripts\shot.ps1 -Screen compare -Theme dark
```
