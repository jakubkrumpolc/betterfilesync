# Live progress and in-app log: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show live folder, file and speed detail during a sync, and keep it with the full log on the Done screen.

**Architecture:** The engine hands its plan to the event sink and says which op each byte belongs to. The app keeps a `LiveRun` (per-op state, folder tree, speed history) behind one short lock; `ProgressSink` updates it, small views go out as `sync-progress`, and two paged commands answer what the screen shows. The interface has one `TransferDetails` part that stays mounted from Syncing to Done.

**Tech Stack:** Rust 2024, Tauri 2, ts-rs, React 19, @tanstack/react-virtual. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-24-live-progress-design.md`

## Global Constraints

- Engine stays free of Tauri and interface code. No change to what a sync does to files.
- Copy workers only take a short lock: no lock held while searching or sending.
- `sync-progress` at most every 100 ms; lists asked for at most every 500 ms, one request at a time.
- A page holds at most 500 rows (`QUERY_LIMIT_MAX`).
- Display paths use `\`. Plain verbs, sentence case. Works at 760x560, light and dark, by keyboard.
- Time excludes pauses and waits. 1 op = 1 MB of work for time left.

## Review Focus

- A cancelled or full-disk run: every planned item is in the log exactly once (T2 `a_stopped_run_lists_the_rest_as_not_done`).
- A copy that restarts after a lost connection: folder and file bytes never pass the size or go backwards (T1 `bytes_name_their_op`, T2 `bytes_never_count_twice`).
- Skipped files: time left and folder state still finish (T2 `a_skipped_file_settles_its_bytes`).
- Runs with nothing to copy, only removals: no NaN, no empty speed graph (T3 `a_run_without_bytes_shows_files_only`).
- 1,000,000 items: a request stays fast (T4 performance test).

### Task 1: Engine tells which op the bytes belong to, and shares the plan

**Files:** Modify `crates/engine/src/exec.rs`, `engine.rs`; Test `crates/engine/tests/control.rs`, `crates/engine/src/engine.rs`

**Interfaces, produces:**
- `Event::Bytes { op: usize, op_done: u64, done: u64 }` (`op_done`: the most any attempt of the op has written, up to its size)
- `EventSink::planned(&self, _plan: &Arc<Plan>) {}` default method, called once by `Engine::sync` before `Started`
- `OpOutcome::is_problem(&self) -> bool`: `Skipped`, except a `NotEmpty` that held nothing back. `problems()` uses it.

- [ ] Failing tests: `bytes_name_their_op` (per op `op_done` only grows, ends at the size, and the ops' last values add up to `done`, also with a lost connection midway), `the_sink_gets_the_plan_first` (planned once, before `Started`, ops as many as `Started.ops`)
- [ ] Implement; `cargo test -p filesync-engine` passes
- [ ] Commit

### Task 2: LiveRun, commands and bindings

**Files:** Create `crates/app/src/live.rs`, `live/folders.rs`, `live/log.rs`, `live/speed.rs`; Modify `progress.rs`, `core.rs`, `core/sync.rs`, `commands.rs`, `lib.rs`, `views.rs`; Test: in those modules and `crates/app/tests/sync.rs`

**Interfaces, produces (camelCase in TypeScript):**
- `ProgressView { state, bytes_done, bytes_total, ops_done, ops_total, files_done, files_total, bytes_left, seconds: f64, problems, active: Vec<ActiveFileView> }` (`current` goes)
- `ActiveFileView { slot: u32, path, action: LogAction, done, size }`; a file keeps its slot
- `LogAction { Copy, Replace, Remove, RemoveFolder, CreateFolder, Rename }`
- `LiveFolderView { path, name, level: u32, loose_files, has_subfolders, open, files, files_done, bytes, bytes_done, problems, state: LiveFolderState { Waiting, Running, Done } }`, `LiveFolderPage { rows, total }`
- `LogFilter { All, Problems, NotDone }`, `LogQuery { search, filter, offset, limit }`
- `LogRowView { path, action, to: Side, size: Option<u64>, result: LogResult }`, `LogResult { Done, Kept, Skipped { kind, detail }, NotDone }` tagged by `type`; `LogPage { rows, total, problems, not_done }`
- `SpeedView { bucket_seconds: u32, bytes: Vec<u64> }`: at most 120 buckets of active time; the bucket doubles when they are full
- `ReportView.active_seconds: f64`
- Commands `sync_folders(expanded, offset, limit)`, `sync_log(query)`, `sync_speed()`. Before any run they return empty pages. They work during the run and until the next finished compare.
- "Files" are copies and file removals. Folder and rename ops are in the log but not in the file counts.

- [ ] Failing tests in `live`: totals per folder and order, loose files, open folders and paging, bytes go up the tree, skipped file settles its bytes, log order with search and filters, stopped run lists the rest, a kept folder is no problem, slots, active time over a pause and a wait, speed buckets double
- [ ] Failing tests in `tests/sync.rs`: `folders_and_log_are_there_during_and_after_a_sync`, `a_new_compare_forgets_the_last_run`
- [ ] Implement; `cargo test --workspace` passes, bindings regenerated
- [ ] Commit

### Task 3: The live view

**Files:** Create `ui/screens/sync/TransferDetails.tsx`, `FolderProgress.tsx`, `TransferLog.tsx`, `CopyingNow.tsx`, `SpeedGraph.tsx`, `useLiveRows.ts`; Modify `SyncScreen.tsx`, `sync.css`, `App.tsx`, `api.ts`, `lib/format.ts` (`fmtSpan`), `lib/rate.ts`, `lib/text.ts` (`logText`), demo and fakes; Tests beside each.

**Interfaces, produces:**
- `api.syncFolders(expanded, offset, limit)`, `api.syncLog(query)`, `api.syncSpeed()`
- `useLiveRows<R>(fetch, key, live)`: rows for the visible window, asked again every 500 ms while live, never two requests at once; late answers for another key are dropped, old rows stay until the new ones come
- `fmtSpan(seconds)`: "45 s", "1 min 25 s", "2 h 5 min"
- `OP_WORK = 1e6`; time left = work left / work rate over 20 s

- [ ] Failing tests: the numbers and time left, `a_run_without_bytes_shows_files_only`, files keep their row, folder rows open and close, log follows the end until scrolled away, search and Problems filter, one request at a time, a failed request says so and recovers
- [ ] Implement; `npm test`, `npm run typecheck` pass
- [ ] Commit

### Task 4: Done, performance, docs

**Files:** Modify `DoneScreen.tsx`, demo, `docs/superpowers/notes/2026-12-app-decisions.md`, `2026-12-manual-pass.md`; Test `DoneScreen.test.tsx`, `crates/app/tests/perf_live.rs` (ignored by default)

- [ ] Failing tests: summary numbers, time without pauses is marked, tab and open folders survive the end of the sync, "Not done" filter only when there is something
- [ ] Performance test, release: 1,000,000 ops in 20,000 folders; each request under 100 ms, handling all events under 5 s
- [ ] Screenshots light and dark, 1000x720 and 760x560; look at them
- [ ] Try the real app with test folders
- [ ] Full suite, clippy, fmt, build; commit
