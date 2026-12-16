# Engine plan 1: decisions and deferred items

This file records the decisions made while building the engine and CLI (plan 1) wherever the plan was silent or wrong, and the review findings deliberately left for later. Plan 2 (the app) starts from here.

## Rulings

Each ruling is listed with what it costs if wrong.

- **R1.** Task 1 skips `git init`, because the repo already existed. *Cost: none.*
- **R2.** `tests/support/mod.rs` allows `dead_code`, because each test binary uses only part of the helpers. *Cost: an unused helper can hide.*
- **R3.** `Item.alt` holds the other side's spelling when the spellings differ, which case-only renames need. *Cost: one extra Option per item.*
- **R4.** A Mirror kind mismatch (a file on one side, a folder on the other) becomes Remove followed by Copy with `replace: None`. *Cost: log wording only.*
- **R5.** The keep-awake test asserts through `unwrap()`. *Cost: a weak test of a three-line guard.*
- **R6.** `RenameCase` is produced only when the item's own name differs. Inside a renamed folder, the folder is one rename instead of one per file. *Cost: none found.*
- **R7.** `Summary.skipped` lists only the outermost blocked items. *Cost: the UI has to expand a folder to see what is inside it.*
- **R8.** An empty-source Mirror suppresses the "large removal" confirmation. *Cost: one fewer redundant warning.*
- **R9.** The ops of one item depend on each other: once one is skipped, the item's later ops don't run, so "keep both" never turns into a replace. *Cost: the remaining ops wait for the next run.*
- **R9a.** A "folder not empty" skip that held back later ops is reported. *Cost: one extra problem line.*
- **R10.** A temp-file name collision never deletes the existing file, because it isn't ours. *Cost: a stray temp file stays until the next sync.*
- **R11 / R11a.** In Update, a skipped copy drops the item's state entry, while a copy that never ran keeps it. *Cost: an item gets copied again once.*
- **R12.** A copy re-run after a reconnect whose target is already in place only sets attributes. *Cost: none found.*
- **R13.** "Missing" on an unreachable side waits for the connection to come back instead of acting. *Cost: one probe per file that truly vanished.*
- **R14.** Copies that moved their target aside but didn't finish drop the item's state, so Two-way converges. *Cost: one re-copy.*
- **R15.** CLI details:
  - every `--leave-out`, `--copy-deleted` and `--resolve` path must exist in the compare;
  - a sync that completes with problems exits 1;
  - `compare` exits 2 when a blocking guard fires;
  - a declined confirmation exits 3;
  - progress goes to stderr.

  *Cost: cosmetic or exit-code changes.*
- **R16.** `filesync sync` prints `Copied <size> in <s> s (<rate>/s).`, which manual check 9 needs. *Cost: one extra line.*
- **R17.** Task 17 was split. The device checks wait for the owner. *Cost: device-only bugs surface later.*
- **R18.** `PairState.written_by`: Two-way treats state written by Update as absent, so pruning a backup under Update never deletes the originals later. Update may read Two-way state. The state format changed to `FSS2`; older files load as "no state". *Cost: after switching from Update to Two-way, the first Two-way run shows copies or conflicts instead of carrying deletions across.*
- **R19.** A full disk keeps exit code 3, as the plan maps it. *Cost: a script reads a full disk as a cancel.*
- **R20.** Parked for plan 2 or later: M5, M7, M8, M9, M11, M12 and M13. They are listed below.
- **R21.** Residual items from the final fix wave were parked for plan 2. They are listed below.

## Parked for plan 2 (app)

- **IPC types.**
  - `ExecOptions.retry_every` serializes as `{secs, nanos}`.
  - `Meta.mtime_ns` is past JavaScript's 2^53 limit. Keep `Compared` and `Plan` on the Rust side, or send milliseconds.
  - Enums are externally tagged; consider `#[serde(tag = "type")]`.
  - Deserialized `RelPath`s are not checked for `..`.
- **Identity.**
  - Split `SyncError::FolderChanged` into "gone" and "different drive". Today an unplugged drive or a renamed folder reads "now on a different drive", and a NAS that drops just before Sync fails instead of waiting.
  - Re-check both sides' identity on Resume and on ConnectionBack. Today a swap made while paused goes unnoticed until an op fails, though everything still lands in restore folders.
  - Cloned drives share a volume serial; consider adding the volume GUID.
- **UX.**
  - Compare is silent for up to 60 s while a NAS wakes, so probe first and show "Waking…".
  - Throttle events in the sink: about 300k events for 100k small files.
  - `query_items` lowercases per call, so search on `key`.
  - Validate "Always leave out" input: `*` excludes everything.
  - A disconnected mapped drive has an empty device name; fall back to "Network drive (Z:)".
  - Don't offer "include loose files" under a left-out parent.
  - Treat `Finished` as 100% progress.
- **Engine edges** (rare, nothing lost):
  - The fold uses `to_lowercase`, which differs from the NTFS case table (final sigma).
  - Created folders don't get the source's hidden or read-only attribute.
  - `inside_clash` is O(entries × clashes).
  - A failed `set_attributes` is never repaired.
  - Nested case renames use the parent's old spelling.
  - The run-folder claim and the state save bypass the `Fs` seam, so they aren't fault-injected.
- **CLI:**
  - The progress line isn't truncated to the terminal width and is drawn even when stderr isn't a terminal.
  - Ctrl+C at the confirmation prompt waits for Enter.
  - `println!` panics if stdout is closed.
  - `--copy-deleted` on a folder is refused; name the files instead.

## Deferred test and tidy-up items (from the final review's triage, none blocking)

- Thin tests:
  - matcher edge cases;
  - multi-guard order and serde shapes;
  - keep-both name wiring and `a (2).txt` numbering;
  - serial-phase pause and drop, `ConnectionLost{Left}`, `parallel_copies` 0;
  - `completed_entry` for RenameCase, KeepBoth, Two-way Replace and multi-op items;
  - `moved_aside` with more than one worker;
  - `compare` exit code 2;
  - the CLI stream split;
  - the zero-seconds speed line;
  - the scan's fail-closed branch, which is tested through a helper only.
- Tidy-ups:
  - the temp-name predicate and `final_rename_fails` hook are duplicated across test files;
  - blocked keys are a `Vec`;
  - the `<id>.state.tmp` name is fixed;
  - the R12 test depends on an exact call count;
  - timing margins in `control.rs`;
  - the R11a test comment.
- Windows edges:
  - `resolve` passes a path longer than 260 characters to `GetVolumePathNameW` without the long-path prefix, which fails safe;
  - `drive_letter` on mount-point roots;
  - detached probe threads;
  - `AwakeGuard` is not `Sync`.

## Manual pass

See `2026-12-manual-pass.md`.
- Checks 1, 2, 7, 8 and 10 passed as local NTFS pre-checks.
- Device checks 3, 4, 5, 6 and 9, and the device runs of the others, are waiting for the owner's SSD and NAS.
