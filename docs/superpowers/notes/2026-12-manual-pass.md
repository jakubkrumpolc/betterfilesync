# Manual pass: FileSync engine on real devices

Status: local NTFS pre-checks done. The device runs wait for the owner.

## Owner's devices

| Device | Model | File system / share path |
|---|---|---|
| External SSD | (to fill in with the owner) | (to fill in with the owner; exFAT preferred, to cover 2-second times) |
| NAS | (to fill in with the owner) | (to fill in with the owner; share path as `\\server\share`, and the mapped drive letter) |

## Setup

1. Build the CLI: `cargo build --release -p filesync-cli`. The binary is `target\release\filesync.exe`.
2. On each of the PC, the SSD and the NAS, make a new folder named `FileSync-test`. Put about 2 GB of copied sample files in the PC one (photos, documents, a few large files, some nested folders). Never use the owner's real folders.
3. Set `FILESYNC_DATA_DIR` to a scratch folder, so test state stays out of `%LOCALAPPDATA%`.
4. Record each result in the table below as pass or fail, with what was seen.

## CLI wording to expect

- Summary: `New: n (size)`, `Changed: n (size)`, `Remove: n (size)`, `Same: n`, and `Conflicts: n` in Two-way.
- `Info: 1 file deleted on <device> since last time won't be copied again.` (singular for 1, plural otherwise). It appears only in Update mode.
- `Warning: 1 conflict will be left alone: <path>`.
- Closing block of `sync`: `Done. <n> copied, <n> replaced, <n> removed (restorable for 30 days).` (removed counts files only), then `Copied <size> in <s> s (<size>/s).` when bytes were copied, then `Skipped:` lines, then `Warning: couldn't save this sync's record: <error>. The next compare may show changes that were already synced.` if the record could not be saved, then `Log: <path>`.
- Connection events go to stderr: `Lost connection to <device>. Waiting for it to come back…` when a side drops, then `Connection to <device> is back.` when it returns.
- Errors on stderr, exit 1, before anything is written: `Not in the compare: <path>`, `Not deleted on <device>: <path>` (`--copy-deleted`), `Not a conflict: <path>` or `Can't resolve <path>: it is a file on one side and a folder on the other.` (`--resolve`), and `The From|To folder is now on a different drive. Compare again.` when a folder changed between the compare and the sync.
- Exit codes: 0 done, 1 error or finished with problems, 2 blocked by a guard, 3 cancelled or confirmation declined.

## Checks

| # | Check | Expected | Result | Notes |
|---|---|---|---|---|
| 1 | Mirror PC -> SSD, then `compare` again | Second compare: New 0, Changed 0, Remove 0, even on exFAT | Device: pending (owner). Pre-check on local NTFS: pass | Mirror copied 6 files (3.0 MB). The second `compare` printed `New: 0 (0 B)`, `Changed: 0 (0 B)`, `Remove: 0 (0 B)`, `Same: 6`, exit 0. |
| 2 | Edit and delete files on the PC, Mirror again | Old versions under `E:\FileSync-test\.filesync-restore\<run>\`, with the folder hidden | Device: pending (owner). Pre-check on local NTFS: pass | Edited `docs/f1.txt`, deleted `docs/f2.txt`, mirrored: `Done. 0 copied, 1 replaced, 1 removed`. Both old versions were under `R\.filesync-restore\2026-12-16 08-53-54\docs\`. `(Get-Item -Force ...).Attributes` gave `Hidden, Directory`; `attrib` showed `H`. |
| 3 | Unplug the SSD during a large Mirror, then plug it back in | "Lost connection to ..." appears, the sync continues by itself and the result is correct; no `.filesync-tmp` files remain after the next sync | pending (owner) | Needs the SSD and hands. |
| 4 | Mirror PC -> NAS by `\\server\share` and by the mapped letter, then `compare` again; run `FILESYNC_TEST_MAPPED=Z:\FileSync-test cargo test -p filesync-engine --test platform -- --ignored` | Both work; the second `compare` prints New 0, Changed 0, Remove 0, which shows modification times survive on the real SMB server; the mapped test passes; comparing the mapped and UNC forms of one folder is refused as overlapping (`The folders overlap: one is inside the other.`, exit 1) | pending (owner) | Needs the NAS. |
| 5 | Leave the NAS until its disks sleep, then `compare` | Waits and succeeds within about 60 s | pending (owner) | Needs the NAS. |
| 6 | Unplug the network cable during a sync to the NAS, then reconnect | Pauses, then continues to a correct result | pending (owner) | Needs the NAS and a cable. |
| 7 | Update PC -> NAS, delete a file on the NAS, Update again | Not copied back; `Info: 1 file deleted on <device> since last time won't be copied again.`; `--copy-deleted <path>` brings it back | Device: pending (owner). Pre-check on local NTFS: pass | Update copied 3 files. After deleting `u2.txt` on the right, the next Update printed `Info: 1 file deleted on This PC since last time won't be copied again.`, `Same: 2`, and the right still had only `u1.txt`, `u3.txt`. `compare` printed the same Info line. `sync --copy-deleted u2.txt` copied 1 file and `u2.txt` was back. Both sides were local, so the Info line names `This PC` for the right side. |
| 8 | Two-way PC <-> NAS: edit different files on each side, then the same file on both | The edits cross over; the shared file is reported as a conflict and left alone; `--resolve <file>=keep-both` gives `name (from <device>).ext` on both sides | Device: pending (owner). Pre-check on local NTFS: pass | After an initial Two-way, edited `a.txt` on the left and `b.txt` on the right: `Changed: 2`, both crossed over. Then edited `shared.txt` on both: `Conflicts: 1`, `Warning: 1 conflict will be left alone: shared.txt`, `0 copied, 0 replaced`, both files unchanged. With `--resolve shared.txt=keep-both`: `Done. 2 copied`, and both sides held `shared.txt` (left's text) and `shared (from This PC).txt` (right's text). Both sides were local, so the suffix names `This PC`; on real devices it should name the other device. |
| 9 | Copy one 5 GB file to the NAS over wired gigabit | At least 90 MB/s, read from the `Copied <size> in <s> s (<size>/s).` line | pending (owner) | Needs the NAS. Local sample only: `Copied 3.0 MB in 0.0 s (145.3 MB/s).` (too small to mean anything). |
| 10 | A folder with a path over 260 characters and emoji names | Copied, then removed into the restore folder, without errors | Device: pending (owner). Pre-check on local NTFS: pass | Built `deep\` plus six 47-character folders plus `🌴 holiday 🎉\`, holding `📷 photo 🎉.jpg` and `ñandú ★.txt`; the full file path was 436 characters. Mirror copied 3 files, exit 0. After deleting `deep` on the left and mirroring again, the right had no `deep` folder and both files were under `R\.filesync-restore\2026-12-16 08-54-40\deep\...\🌴 holiday 🎉\`. No errors, exit 0. |

## Observations from the pre-checks

- The removal warning counts files (`2 files will be removed`), while the closing line counted every item, folders included (`10 removed`). Fixed in the final fix wave: the closing line now counts files only, so the two numbers agree.
- Both pre-check sides are on this PC, so both device names are `This PC`. The device runs will show whether the names read well when they differ.

## Performance (release, this PC)

- Scan of 100,000 files: 2.1 s (limit 10 s).
- Compare plus summarize of 1,000,000 files: 3.2 s plus 0.3 s, peak 582 MiB including the test's own inputs (limit 1 GiB).

## App checks (pending owner)

Run these in the app, with test folders only, as in Setup above.

| # | Check | Result | Notes |
|---|---|---|---|
| A1 | Mica on Windows 11, and dark mode follows Windows. | pending (owner) | |
| A2 | The accent colour follows a change in Windows Settings once the window regains focus. | pending (owner) | |
| A3 | Plugging the SSD in or out updates its panel within 2 s. | pending (owner) | |
| A4 | A NAS with sleeping disks shows "Waking HOMENAS…", then becomes ready. | pending (owner) | |
| A5 | Dragging a folder from File Explorer onto each panel. | pending (owner) | |
| A6 | A Recent pair after the SSD's drive letter changed. | pending (owner) | |
| A7 | Pause, swap the SSD for another with the same letter, resume: the sync waits and writes nothing to the other SSD. | pending (owner) | |
| A8 | The taskbar button shows progress, and turns yellow while paused or waiting. | pending (owner) | |
| A9 | A notification appears when the window isn't focused at the end. | pending (owner) | |
| A10 | The whole flow works with the keyboard only. | pending (owner) | |
| A11 | Closing the window during a sync asks first. | pending (owner) | |
| A12 | The installer installs per user, and the app starts from the Start menu. | pending (owner) | |
| A13 | Open log and Open restore folder open the right place, including a restore folder on the NAS. | pending (owner) | |
| A14 | Unplugging the drive mid-sync shows "Lost connection to …" and the sync carries on once it is back. | pending (owner) | |
| A15 | A full destination stops with "Stopped: … is full." | pending (owner) | |
| A16 | The folder picker opens at the chosen drive. | pending (owner) | |
| A17 | On Windows 10 the window has a plain background, if a Windows 10 PC is at hand. | pending (owner) | |
| A18 | A long transfer to the NAS and to the SSD: speed, time left, folders and the log look right, and the time left settles. | pending (owner) | |
| A19 | Pausing or losing the connection stops the clock; the summary's time says "without pauses". | pending (owner) | |
| A20 | "Safely remove" on the SSD: it can be unplugged, and its tray icon is gone. With a file on it open, the message says that it is in use. | pending (owner) | |
| A21 | "Check copies" on: a transfer to the SSD and to the NAS ends with "all checked", at a bearable speed. | pending (owner) | |
| A22 | A renamed folder is moved on the exFAT SSD and on the NAS, not copied. | pending (owner) | |
| A23 | History shows the transfers from before 0.3.0. "Use these folders" says which drive is missing when the SSD is unplugged. | pending (owner) | |
| A24 | The first start of FastFileSync brings over the settings, Recent and History of FileSync 0.3.0; after FileSync is uninstalled they are still there. | pending (owner) | |
| A25 | The first real update (to the version after 0.4.0): the notice shows, the app closes, installs and opens again as the new version. | pending (owner) | |
| A26 | "Overwrite" on the exFAT SSD and on the NAS: changed files are replaced, removed ones are gone, and there is no new restore folder. | pending (owner) | |
| A27 | "Keep the screen on" on: the screen stays on during a transfer longer than the PC's screen timeout, and turns off as usual afterwards. | pending (owner) | |
| A28 | Drives shows the health of the PC's own drives and says something sensible for a USB SSD, a hard disk and the NAS. | PC and one USB SSD pass (2026-12-26); others pending (owner) | |
| A29 | "Test speed" on the external SSD and on the NAS gives believable numbers and leaves no files behind. | pending (owner) | |
| A30 | A schedule to the NAS runs at its time with the app closed: only on the taskbar, a notification at the end, and the app is gone. | local folders pass (2026-12-26); NAS pending (owner) | |
| A31 | A time missed because the PC was off or asleep is made up for when it is on again. | pending (owner) | |
| A32 | Uninstalling takes the schedules out of the Task Scheduler; an update leaves them. | pending (owner) | |
