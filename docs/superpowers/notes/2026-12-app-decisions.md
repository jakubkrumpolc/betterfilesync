# App plan 2: decisions and deferred items

Decisions made while building the app (plan 2) where the plan was silent or wrong, and review findings left for later. Engine decisions are in `2026-12-engine-decisions.md`; checks that need real devices are in `2026-12-manual-pass.md`.

## Rulings

Each is listed with what it costs if wrong.

**Behaviour**
- **P1.** "Stop and close" uses a state flag checked when the sync ends. *Cost: a small refactor.*
- **P2.** The app reads `LOCALAPPDATA` directly, like the CLI. *Cost: none.*
- **P3.** Any failure to resolve a folder before a sync, access denied included, reads "can't be found any more". *Cost: slightly imprecise wording.*
- **P4.** `inspect_folder` puts only the first look at a folder under the 60 s limit; free space is read after it answers. *Cost: a rare slow background thread.*
- **P5.** The top folder itself can't be left out. *Cost: none.*
- **P6.** The file list and folder rows can still be read during a sync. *Cost: none.*
- **P7.** If a pause and a lost connection overlap, the state shown is the one still holding the sync. *Cost: none.*
- **P8.** A state change restarts the 100 ms progress window, and a cancel is checked again after waiting for the folders. *Cost: none.*
- **P9.** The app starts in Update mode, which never removes anything. *Cost: one constant.*
- **P10.** "Waking …" is used only for network folders and external drives. *Cost: wording.*
- **P11.** While a dropped folder is being checked, Compare is off. *Cost: none.*
- **P12.** An abandoned compare never replaces a newer one. *Cost: none.*
- **P13.** Ticking a "deleted on the right" file may also change its left-out state, so that the tick is true. *Cost: extra entries in Recent.*
- **P14.** Files under a left-out folder can't be ticked on their own. *Cost: none.*
- **P15.** "Keep both" is offered only when both sides hold a file. *Cost: none.*
- **P16.** A sync that only skipped files ends with "Done. Nothing was copied."; "Show all" stops at 500 paths per group, and the log has the rest. *Cost: wording.*
- **P17.** A Two-way sync that only removes files says so, instead of "Will copy 0 B". *Cost: wording.*
- **P18.** Folder rows show a partly left-out state, and folder-only changes can be synced. This replaced an earlier ruling to leave row counts alone. *Cost: none.*
- **P19.** Only one copy of the app runs; a second launch brings up the first (`tauri-plugin-single-instance`). *Cost: one dependency.*
- **P20.** Relative times: "N days ago" up to 6 days, "Last week" up to 13. *Cost: wording.*
- **P21.** Save, find-next, caret-browsing and developer-tools keys and Ctrl+wheel are blocked too. *Cost: no F12 in development.*

- **P30.** A folder that will still hold something (a left-out or skipped item, a file copied to the other side, or an always-left-out name) is neither planned nor counted for removal; the file list shows it as "Left alone". A folder that must make way for a file is still tried, so the problem is reported (R9a). *Cost: none.*
- **P31.** A file that makes way for a folder counts as a removal, not as changed: in the totals, the warning, the large-removal check and the folder rows. *Cost: none.*
- **P32.** If `settings.json` can't be read, it is tried again at every compare, and when Settings opens or changes. While the names are missing, or after a damaged file, the Compare screen and Settings say so; Sync stays available. After a damaged file this ends when a name is saved or FileSync restarts. *Cost: a sync can still be run without the names, after the warning.*

**Live progress and the log** (see `2026-12-24-live-progress-design.md`)
- **P33.** The bar, its percentage and the time left all count one item as 1 MB of work besides its bytes. By bytes alone the bar stands at 100% while thousands of removals or tiny files are left. *Cost: the percentage can differ slightly from the size shown.*
- **P34.** The numbers are looked at again every second without news, so a share that hangs shows 0 B/s after a few seconds. *Cost: none.*
- **P35.** The Done buttons are in a bar at the bottom, not where Pause and Cancel were: a late press on Cancel must not start a new transfer. *Cost: layout only.*
- **P36.** A folder that is through shows a full bar even if files in it were skipped; its status names the problems. *Cost: none.*
- **P37.** Time left is rounded: to 5 s from a minute up, to a minute from ten minutes up. *Cost: none.*
- **P38.** The log can be asked for its newest rows, so following it takes one request. *Cost: one optional field.*
- **P39.** The search and filter outlast a look at the other tab; the place in the log doesn't. *Cost: none.*
- **P40.** Of a log longer than 250,000 rows, only the end is listed, and a line above says so; search and filters look through all of it. A browser can't show a taller list on a scaled display. *Cost: the oldest rows can't be scrolled to.*
- **P41.** A folder is "Waiting" until its first file is reached, although all folders are created before the first copy. One with a file that was held back by another item's problem ends as "Not finished". *Cost: none.*
- **P42.** The taskbar goes by the same work as the bar in the window (P33). *Cost: none.*

**Build and code**
- **P22.** The app installs into `%LOCALAPPDATA%\FileSync` by default, which is also the data folder. Uninstalling leaves the data. *Cost: files left behind.*
- **P23.** Mica is decided from the Windows build number. *Cost: a see-through window if Mica fails on Windows 11.*
- **P24.** Commands with plain return types take `AppHandle`; the taskbar is cleared when a sync ends without a run. *Cost: none.*
- **P25.** The Content Security Policy allows Tauri's own IPC address. *Cost: none.*
- **P26.** `crates/app/.gitignore` ignores generated schemas; `shot.ps1` uses virtual time, reduced motion and its own Edge profile; `subscription` and `dropEventOf` are shared helpers; StartScreen's checks and drops are hooks. *Cost: none.*
- **P27.** Two engine tests changed: a moved folder is reported as gone, and one search test uses a longer needle. *Cost: none.*
- **P28.** Commit trailers name the model that did the work, not the one in the plan. *Cost: none.*
- **P29.** Everything the final review listed as "can wait" is deferred below. *Cost: the items stay.*

## Deferred

**Behaviour**
- A case-only folder rename reads "Will rename 1 folder." while its row is hidden or says "No changes".
- A compare that fails on a share that has just woken can return to Start without a message.
- A sync that only adds folders ends with "Done. Nothing needed copying."
- A failed Recent save, a failed "Remove from Recent" and startup errors show nothing in the release build.
- After Cancel and then Compare, the old scan's counts can show briefly.
- A second click on a tick before the first is answered repeats the first.
- A fast double-click on a remove button in Settings can remove two names; a failed removal marks the input as invalid.
- Finishing, and the first 2 s of a run or after a resume, show "0 B/s"; Pause drops keyboard focus.
- The compare screen's full file list goes blank near its end beyond about 465,000 rows at 200% display scale (930,000 at 100%): it lacks what P40 does for the log.
- In the log, the tooltip of a skipped file has only Windows' own message, not the sentence that may be cut off.
- A finished run's plan stays in memory until the next compare is done, about 200 MB for a million items.
- One failed page in the file list hides "Loading…" elsewhere; a failed folder lookup leaves a tick box that may do nothing; a quick untick after a folder opt-out is saved on its own as well.
- Children of an "Always left out" folder say "Left out this time"; no message when every folder is unchanged.
- No right-click Paste; no feedback in the chooser while a picker is open; a drive with unreadable space says "Network"; the network path hint isn't linked to its input.
- Recent paths can't be selected and have no full-path tooltip. There is no laptop icon.
- "1 file … because they were" grammar.
- A folder check that loses its thread reads as timed out; unknown Windows codes skip the general fallback; a failed thread start panics.
- Settings and Recent: the file version isn't checked, stored names aren't validated on load, unknown ids are ignored, and the temporary file name is fixed.
- The old compare stays in memory during the next one. The `:` check will refuse valid macOS names.
- A cancel sent before a compare registers itself is lost; the interface has already moved on.

**Tests and tidy-up**
- Live progress: the performance test asks at 500,000 finished files, not at 1,000,000, and has no search without a match; no test of the live log uses a full disk or checks that its paths are unique.
- Thin tests: view conversions, folder error branches, left-out seeds from Recent, `set_resolution` outside Two-way, progress ordering across threads, one test that would hang instead of fail, one empty assertion, close-request and event names, Segmented and Menu keys, time boundaries, UNC edge cases, the focus guard on Start, closing after a failed close or after Cancel, a rejected settings removal.
- Tidy-up: the duplicate "same folder" check and `let lost` in `exec.rs`; dependency order and a test closure in the engine; `directories` in `package.json`; the join match in `start_sync`; the Recent lock held while locating drives; the lock-order note in `core.rs`; an old comment in `state.ts`; the unused Checkbox guard; Menu's Home/End, ArrowUp and keys; Dialog's first focus; duplicate demo fixtures; the drop event cast and comment; a late theme reply; `busy` in BottomBar; repeated button-row styles.

## Clearer sizes before a transfer (2026-12-24, owner's request)

- The compare screen leads with the size to copy, then the files and the free space on the side that gets them. Each totals tile shows its size too.
- "About X after" leaves out what is replaced or removed, because that stays in the restore folder on the same drive. It is not shown when files go both ways, as both folders may share a drive.
- After a sync that broke off, the big size is hidden until the next compare, because it no longer holds.
- The settings icon is a toothed gear. The old one, a circle with loose rays, read as a light/dark theme switch.

## Folders in the file list, and What's new (2026-12-24, owner's request)

- The full list is a tree. In each folder its subfolders come first, then its files. All folders start open, so nothing is hidden until someone closes it; Collapse all and Expand all are above the list.
- Searching has its own open and closed folders, all open at first, so a match is never hidden by a folder closed while browsing.
- A folder's row counts the files and bytes of the rows that match the current filter and search, not of the whole folder.
- A folder whose shown items are all left out has a mixed tick, not a full one.
- The core builds the tree and sends only the rows on screen. One request on 1,000,000 files takes about 0.1 s; the test's limit is 1 s.
- Indents stop at 8 levels, and the header names the folder while its row is scrolled away.
- "Version history" means what is new in each version of FileSync. It is in Settings, next to the version, and comes from `ui/lib/releases.ts`. A test fails when the app's version has no entry there.
- The version is 0.2.0: the owner has 0.1.0 installed.

## Theme (2026-12-24, owner's request)

- Settings has Auto, Light and Dark. Auto follows Windows and is the default. The choice is saved in `settings.json`; a file without it loads as Auto.
- The core sets the theme of the window. The title bar, Mica and the page's `prefers-color-scheme` follow it, so the interface has no theme setting of its own.
- It is set before the window shows, so the other theme doesn't flash.
- A theme that can't be saved is not used, and Settings says why.

## Version 0.3.0 (2026-12-25, owner's request)

The design is in `../specs/2026-12-25-v0.3.0-design.md`. What was settled on the way:

**Moved and renamed files**
- On by default. It saves copying and never removes more than the mode allows.
- Update only moves a file that was in sync at its old place before. A file on the right that merely looks like a new one on the left is left alone, and the new one is copied.
- Moves have their own tile and filter. They are not part of the size to copy, because nothing is copied.
- A folder that a move left empty is removed, in Update too.

**Checking copies**
- Off by default, because every copy is read back, which about doubles the reading. A copy that differs is a problem of that file; the old version stays in place.
- With checking on, a file is also compared before it is moved, so "all checked" can appear under both numbers.

**History**
- `history.json` keeps the last 500 syncs. The files of a sync come from its log, so an old entry without its log shows only the numbers.
- Syncs from before 0.3.0 are read from their logs once. The logs don't say how long a sync took, how much it copied or where the restore folder is, so those are missing there.
- "Use these folders" needs both drives connected. It finds them again by volume, not by letter.
- A cancelled sync is listed. A compare without a sync isn't.

**Safely remove**
- The button is there for USB drives only, also when Windows calls the disk fixed, as it does for most SSDs. Never for the drive Windows is on.
- The tests use a made-up drive. Ejecting a real one is part of the manual pass.

**Numbers after a transfer**
- No average speed below half a second: a few bytes in no time say nothing.
- "Nothing needed copying" is said only when nothing was done at all.
- In a window under 900 px, five or six totals tiles have no dots, so that long numbers fit. The buttons at the bottom may take two lines.

**From the review**
- In Update, a file that was deleted on the left stays on the right as an archive. If a file like it appears on the left later, it is copied, and the archived one stays where it is. So after an upgrade the first Update sync of a pair recognises no moves: only the state saved by 0.3.0 tells which files were in sync.
- A file that can't be moved, or turns out to differ, is copied.
- Reading copies back counts as work: it is in the progress and in the time left.

**Speed**
- Measured on the owner's PC only (Windows 11, one NVMe SSD, Windows Defender on). No NAS and no external drive were there to measure on.

| | Before | After |
|---|---|---|
| Listing 100,000 files | 2.4–2.8 s | 0.4–0.55 s |
| The same over a share of this PC | 34 s | 15 s |
| Comparing 1,000,000 files on each side, after listing | 2.3 s | 0.32 s |
| Copying 4,000 files of 10 KB | 6.5–9.0 s | 3.6–3.7 s |
| Moving 2,000 files of a renamed folder | 21 s | 1.6 s |
| Replacing 2,000 changed files | 6.4–6.8 s | 2.9–3.8 s |
| Removing 2,000 files | 0.8–1.1 s | the same |
| Copying one file of 1 GB | 1.0 s | the same |

- 32 small files at once, and 4 of 1 MB or more. The screen shows at most 4 of them.
- Renames between folders on one drive take turns: overlapping ones take Windows about ten times longer.
- Each copy is still written through to the drive before it gets its name. Without that, small files would take half the time, but a power cut could leave damaged files that look right.
- Each file is asked for its size and time, because a listing can be out of date for a file with two names. Only a network share that says it has no hard links is trusted to list them right; that takes under a second for 100,000 files. Which of the two the owner's NAS is, is still to be seen.
- A review of the speed work found four things, all fixed: a changed file could be missed on another Windows PC's share, a hidden file could become visible on a NAS, a part of a file could stay behind after a lost connection, and Cancel was not noticed in empty folders. Its random tests lost no file.
- Tried without a gain, and left out: stricter compiler settings, writing files in batches and renaming them afterwards, showing the window before its first frame. Opening the app takes 1.1–1.7 s, of which 0.15 s is FileSync's own; the rest is the web view of Windows.

**Known small things, left for later**
- Two windows, or a reload in the middle of a sync, are not looked after specially.
- A damaged `history.json` is rebuilt from the logs without a word, and one that can't be read looks empty.
- Syncs read from old logs are matched to Recent by path only.
- A double click, or holding Enter, on a row in History opens it twice.
- After Back, and after a drive was removed, the keyboard focus starts at the top.
- A very large past log is held in memory as a whole.
- A folder's row doesn't say how many files were moved out of it, and a search doesn't find a moved file by its old place.
- "Safely remove" says "in use" for every refusal of Windows.

## Version 0.4.0

**The new name**
- The app is FastFileSync. The crates, the command-line tool `filesync`, `FILESYNC_DATA_DIR`, and what is written on drives (`.filesync-restore`, `*.filesync-tmp`) keep their names, so drives used with 0.3.0 go on working.
- It installs beside FileSync, and copies FileSync's data once. FileSync's folder is only read. If FileSync is still open, it asks to close it first.
- What can't be copied is tried again at the next start. If that is the settings, the app says so, as names to leave out would be missing.

**Updates**
- A version that was found is asked for again at each start. Only "nothing new" is remembered, for a day.
- Tried in a copy of the app with its own key and a local server, with a stand-in for the installer: a good update, a changed file, a signature for another version, an older version, no release, a broken and a stalled download. Only the good one was started.
- The installer has no paid certificate, so Windows may warn at the first install by hand. An update the app downloads has no internet mark.
- Losing the key means: every copy has to be installed by hand once more.

**The icon**
- `scripts/icons.mjs` makes all files from three drawings. macOS 26's light, dark and tinted versions need Apple's own tool, on a Mac.

## Version 0.5.0

**Overwrite**
- Whether old versions are kept belongs to the compare, not to the sync: a sync does what the screen before it said. Changing it means comparing again.
- Only the exact file the comparison saw (size and time) is replaced, removed or deleted. One that changed since is skipped and reported, whether old versions are kept or not: a sync from the queue can come hours after the review. A file that has appeared since goes into the restore folder, and so does the old file of a move, as the user was told that it moves.
- The new file is renamed over the old one in one step. Read-only files are made writable for that moment, and read-only again if it fails.
- The room needed is the most in use at any moment: removals come first. Large and small files are copied side by side, so neither counts on the space that the other frees. The check may ask for a little more than needed, never less.
- The choice is for two folders on two drives, not for two paths. The start screen, "Compare again" and the compare itself each check the drive, and go back to keeping old versions when another one has got the letter.
- A pair keeps its choice in Recent. Another folder on either side, or a swap, goes back to keeping old versions; so does "Use these folders" in History.
- Measured on an internal SSD: overwriting saves space, hardly any time.

**Room**
- Restore folders that the next sync will delete count as free space, and so do the temporary files of a transfer that broke off. Before, both could block a sync that would have fitted, and the temporary files stayed for good. A folder that then can't be deleted ends the sync cleanly when the drive is full.

**Recent**
- "Compare again" waits until both folders have answered. Any other choice made meanwhile, or a missing drive, ends the wait, so nothing starts by surprise later. It never syncs by itself.
- Saved transfers were dropped by the owner: Recent is enough.

**Screen**
- The PC was always kept awake during a sync. The new switch keeps the screen on too. It is off by default.

**Drives and the estimate**
- Health without administrator rights: NVMe drives answer themselves, others only through what Windows says. A drive that says nothing is never called healthy.
- An estimate comes from the last transfer between the same drives in the same direction, if it was large enough and its files were of a similar size; else from a test, if that is switched on; else there is none.
- An answer of the test counts only while what will be copied is still the same.

**Queue**
- It holds whole compares, so it lives in memory. Nothing is compared again: the engine refuses files that changed since.
- Folders that an earlier transfer in the queue changes can't be in it twice.
- One that didn't start goes back into the queue; one that started never does. Each is tried once per run.
- An update closes the app, so it isn't installed while the queue holds something.
- After any other sync that changed one of its folders, an entry is marked: it doesn't run, and offers to compare again.
- "Back" on a compare opened from the queue puts it back, so looking at one never loses it. What was agreed to holds for that; a sync from there asks again.

**Schedules**
- Windows' Task Scheduler starts the app; nothing of ours runs in between. It is used through its COM interface: `schtasks.exe` answers in the user's language and can't be asked reliably.
- The tasks have a folder of their own. Uninstalling removes it, an update doesn't. The app puts back a missing one when it opens.
- A schedule never syncs "confirmed": what would need a yes doesn't run.
- It waits while someone uses the app: ten seconds without a touch, or ten minutes on a compare or an open dialog.
- One that was missed, because the app was closed by the user or updated, is said on the start screen. It isn't made up for later.
- An update starts the app again; a mark on the disk keeps that start from being taken for one of a schedule.
- A damaged list of schedules or settings is said until the user has seen it. Files are written whole or not at all.
- A window gets a focus event while it is still being made. Only one that is on screen counts as looked at; else the app would stay open.
