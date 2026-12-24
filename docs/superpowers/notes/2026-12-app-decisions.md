# App plan 2: decisions and deferred items

Decisions made while building the app (plan 2) where the plan was silent or wrong, and review findings left for later. Engine decisions are in `2026-12-engine-decisions.md`; checks that need real devices are in `2026-12-manual-pass.md`.

## Open problem to fix next

- **A folder removal that can't happen is offered after every compare.** In Mirror, a folder that exists only on the right and still holds something the sync won't touch (an unticked item, an "Always leave out" or built-in name such as `Thumbs.db` or `node_modules`, or a skipped item) is counted as "Will remove 1 empty folder", with Sync on. The run keeps the folder, ends with "Done. Nothing needed copying.", and the next compare says the same. No data is at risk. Fix: don't plan or count the removal of a folder that will keep something; the scan has to record that a folder holds excluded names.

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
- **P18.** Folder rows show a partly left-out state, and folder-only changes can be synced. This replaced an earlier ruling to leave row counts alone. *Cost: see the open problem above.*
- **P19.** Only one copy of the app runs; a second launch brings up the first (`tauri-plugin-single-instance`). *Cost: one dependency.*
- **P20.** Relative times: "N days ago" up to 6 days, "Last week" up to 13. *Cost: wording.*
- **P21.** Save, find-next, caret-browsing and developer-tools keys and Ctrl+wheel are blocked too. *Cost: no F12 in development.*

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
- A Mirror that puts a folder where a file was moves that file to the restore folder, but the removal warning doesn't count it.
- If `settings.json` can't be read at startup, "Always leave out" names don't apply in that session, and nothing says so until a save fails.
- A case-only folder rename reads "Will rename 1 folder." while its row is hidden or says "No changes".
- A compare that fails on a share that has just woken can return to Start without a message.
- A sync that only adds folders ends with "Done. Nothing needed copying."
- A failed Recent save, a failed "Remove from Recent" and startup errors show nothing in the release build.
- After Cancel and then Compare, the old scan's counts can show briefly.
- A second click on a tick before the first is answered repeats the first.
- A fast double-click on a remove button in Settings can remove two names; a failed removal marks the input as invalid.
- Finishing shows "0 B/s"; the speed goes stale if a share hangs without an error; Pause drops keyboard focus.
- One failed page in the file list hides "Loading…" elsewhere; a failed folder lookup leaves a tick box that may do nothing; a quick untick after a folder opt-out is saved on its own as well.
- Children of an "Always left out" folder say "Left out this time"; no message when every folder is unchanged.
- No right-click Paste; no feedback in the chooser while a picker is open; a drive with unreadable space says "Network"; the network path hint isn't linked to its input.
- Recent paths can't be selected and have no full-path tooltip. The gear icon looks like a sun, and there is no laptop icon.
- "1 file … because they were" grammar.
- A folder check that loses its thread reads as timed out; unknown Windows codes skip the general fallback; a failed thread start panics.
- Settings and Recent: the file version isn't checked, stored names aren't validated on load, unknown ids are ignored, and the temporary file name is fixed.
- The old compare stays in memory during the next one. The `:` check will refuse valid macOS names.
- A cancel sent before a compare registers itself is lost; the interface has already moved on.

**Tests and tidy-up**
- Thin tests: view conversions, folder error branches, left-out seeds from Recent, `set_resolution` outside Two-way, progress ordering across threads, one test that would hang instead of fail, one empty assertion, close-request and event names, Segmented and Menu keys, time boundaries, UNC edge cases, the focus guard on Start, closing after a failed close or after Cancel, a rejected settings removal.
- Tidy-up: the duplicate "same folder" check and `let lost` in `exec.rs`; dependency order and a test closure in the engine; `directories` in `package.json`; the join match in `start_sync`; the Recent lock held while locating drives; the lock-order note in `core.rs`; an old comment in `state.ts`; the unused Checkbox guard; `Bar`'s missing name; Menu's Home/End, ArrowUp and keys; Dialog's first focus; duplicate demo fixtures; the drop event cast and comment; a late theme reply; `busy` in BottomBar; repeated button-row styles.
