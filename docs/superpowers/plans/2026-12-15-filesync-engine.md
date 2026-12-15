# FileSync Engine Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the FileSync sync engine as a tested Rust library (scan, compare, plan, copy safely, restore folder, per-pair state, device identity), plus a small `filesync` command-line tool for trying it on real drives.

**Architecture:** A Cargo workspace with two crates. `crates/engine` (`filesync-engine`) has no interface code. Its pure parts (paths, excludes, compare, selection, summary, guards, plan) are unit-tested in memory. Its side-effecting parts go through two seams: the `Fs` trait for file operations, which allows fault injection, and the `platform` module, the only place with Windows API calls. `crates/cli` (`filesync`) drives the engine's `Engine` facade, the same API the Tauri app will use.

**Tech Stack:**
- Rust stable 1.100 (installed), edition 2024, target `x86_64-pc-windows-msvc`
- Crates: `serde`, `thiserror`, `unicode-normalization`, `walkdir`, `chrono`, `fastrand`, `postcard`, `blake3`, `windows`, `clap`, `ctrlc`
- Dev crates: `tempfile`

**Spec:** `docs/superpowers/specs/2026-12-15-filesync-design.md` (approved). Read it alongside this plan.

**Plan series:** This is plan 1 of 2. Plan 2 covers the Tauri app, the React interface, Recent, settings and the installer. It is written after this plan is finished, against the engine's real API.

## Global Constraints

- Windows 11 is the main target; Windows 10 (22H2) must also work. Use no API newer than Windows 10.
- Two files **differ** when their sizes differ or their modification times are **more than 2 seconds** apart (`TIME_TOLERANCE_NS = 2_000_000_000`). Folder times are never compared.
- **"Right newer"** means the right file's time is more than 2 s after the left file's. Otherwise the left counts as newer, including equal times with different sizes.
- The **left side is never modified** in Mirror or Update. That includes its temporary files and its restore folder.
- Nothing on a destination is ever deleted outright. Removed or replaced versions move into `.filesync-restore\<YYYY-MM-DD HH-MM-SS>\<relative path>` inside that side's sync folder.
  - Run folders older than **30 days** are deleted at the start of the next sync that writes into that folder, and at no other time.
- Renames that move user data never replace an existing file (no-replace rename).
- **Guard rails:**
  - Mirror from an empty source is blocked.
  - Removing more than **1,000** files, or more than **25%** of a side's files, needs confirmation.
  - Writing more bytes than the side's free space is blocked.
  - Overlapping folders are blocked.
- **Always excluded** (matched by name at any depth, case-insensitive; `*` is the only wildcard):
  `$RECYCLE.BIN`, `System Volume Information`, `Thumbs.db`, `.filesync-restore`, `*.filesync-tmp`, `*.ffs_db`, `*.ffs_tmp`, `*.ffs_lock`, `@eaDir`, `#recycle`, `#snapshot`, `@Recycle`, `.@__thumb`, `.DS_Store`, `._*`
- Temporary copies are named `.~fs<8 hex digits>.filesync-tmp`, in the target file's own folder.
- Symlinks and junctions are never followed. They are listed as skipped.
- Paths over 260 characters and Unicode names must work. Every filesystem call uses `paths::long_path`/`RelPath::to_os`.
- Names that differ only in case or in Unicode normalization form are the same file. The matching key is NFC + lowercase.
- Windows API calls live only in `crates/engine/src/platform/`. Other modules use `std` and the `Fs` trait.
- The engine crate contains no Tauri or interface code. The CLI's user-facing text is English, sentence case, and contains no Windows-only words such as "Recycle Bin".
- Every public data type the interface will need derives `serde::{Serialize, Deserialize}` with `#[serde(rename_all = "camelCase")]`.
- Never poll a network share in the background.
- The reachability probe waits up to `WAKE_TIMEOUT` = 60 s so a NAS can wake its disks.
- Before every commit, run `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`.
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

The spec implies these five failure modes, but no single spec section spells them out. Each one is pinned by a test in the task named after it.

1. **A source folder that can't be read during the scan** (permissions, a read error, an SSD unplugged halfway). Expected: its contents count as unknown. Nothing under that path is removed or replaced on either side, and the folder is listed as skipped. It must never be treated as empty. Tests: Task 3 `unreadable_folder_is_blocked_not_empty`, Task 4 `blocked_folders_leave_both_sides_alone`.
2. **Two entries on one side whose names differ only in case or Unicode form** (a case-sensitive NAS share, files written by a Mac). Expected: both are left alone and reported as a name clash. Neither overwrites the other, and the other side's same-named file isn't removed. Tests: Task 3 `unicode_twins_are_a_name_clash`, Task 4 `name_clash_leaves_the_other_side_alone`.
3. **A source file that changes while it is being copied** (a recording, a document being saved). Expected: the copy is discarded and the file is skipped and reported. The destination's old version stays in place, and no temporary file is left. Test: Task 10 `source_changing_during_copy_is_skipped`.
4. **Update-mode files deleted on the destination and left unticked, followed by a run that fails or is cancelled.** Expected: next time they are still recognized as "deleted on the destination" and never copied back. Test: Task 13 `update_deletions_survive_a_failed_run`.
5. **The same NAS folder chosen once through a mapped drive letter and once by its `\\server\share` path**, or with the share name in different letter case. Expected: it is recognized as the same folder, so overlap is blocked and the stored state is shared. Tests: Task 12 `overlap_detects_same_or_nested_folders` and the manual `mapped_drive_resolves_to_unc`.

---

## File Structure

```
Cargo.toml                         workspace: members = ["crates/*"], resolver = "3"
.gitignore                         /target
crates/engine/Cargo.toml           package filesync-engine
crates/engine/src/lib.rs           module list + re-exports
crates/engine/src/paths.rs         RelPath, Key, long_path
crates/engine/src/model.rs         Side, Mode, Kind, Meta, Entry, Present, PerSide
crates/engine/src/excludes.rs      default + user exclude names
crates/engine/src/scan.rs          directory walk -> Tree
crates/engine/src/state.rs         PairState types, next_state, PairKey, StateStore
crates/engine/src/compare.rs       Tree x Tree (+ state) -> Comparison (the 6.1 / 6.6 rules)
crates/engine/src/selection.rs     left-out folders, opt-ins, conflict resolutions
crates/engine/src/summary.rs       totals, warnings, folder rows, file-list query
crates/engine/src/guards.rs        guard rails before Sync
crates/engine/src/plan.rs          Comparison + Selection -> ordered Ops
crates/engine/src/fs.rs            Fs trait, RealFs, ProblemKind
crates/engine/src/restore.rs       restore folder: stash + 30-day purge
crates/engine/src/exec.rs          runs a Plan: safety steps, parallel copies, pause/cancel/reconnect
crates/engine/src/log.rs           run log file
crates/engine/src/engine.rs        Engine facade: compare / check / sync
crates/engine/src/platform/mod.rs  platform API (trait + free functions), overlaps, probe
crates/engine/src/platform/windows.rs   Windows implementation
crates/engine/src/testutil.rs      #[cfg(test)] in-memory tree/state builders
crates/engine/tests/support/       shared integration-test helpers (fixtures, fake Fs, invariants)
crates/engine/tests/*.rs           scan, fs, exec, control, platform, e2e, faults, perf
crates/cli/Cargo.toml              package filesync-cli, [[bin]] name = "filesync"
crates/cli/src/main.rs             argument parsing + output
crates/cli/tests/cli.rs            runs the built binary
docs/superpowers/notes/            manual test pass notes (Task 17)
```

---

### Task 1: Workspace, paths and core types

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `crates/engine/Cargo.toml`, `crates/engine/src/lib.rs`, `crates/engine/src/paths.rs`, `crates/engine/src/model.rs`
- Test: `#[cfg(test)] mod tests` inside `paths.rs` and `model.rs`

**Interfaces:**
- Produces (`paths`):
  - `RelPath`: a path inside a sync root, `/`-separated, spelled as on disk; `""` is the root.
    - `new(&str) -> RelPath`: turns `\` into `/` and trims slashes at both ends.
    - `root()`, `as_str()`, `join(&str)`, `parent() -> Option<RelPath>`, `name() -> &str`, `depth() -> usize`, `key() -> Key`, `to_os(&self, root: &Path) -> PathBuf`.
  - `Key`: NFC + lowercase form of a `RelPath`.
    - `Ord` compares component by component, so a folder's subtree sorts contiguously.
    - `is_within(&self, ancestor: &Key) -> bool`: true when equal or a descendant.
    - `ancestors(&self) -> impl Iterator<Item = Key>`: from the parent up to the root.
  - `long_path(&Path) -> PathBuf`: makes the path absolute and adds `\\?\` (or `\\?\UNC\`) once, on Windows only.
- Produces (`model`):
  - `Side { Left, Right }` with `other()`.
  - `Mode { Mirror, Update, TwoWay }`, `Kind { File, Dir }`.
  - `Meta { size: u64, mtime_ns: i64, readonly: bool, hidden: bool }`, which is `Copy`, with:
    - `same_content(&Meta) -> bool`
    - `newer_than(&Meta) -> bool` (more than 2 s later)
    - `TIME_TOLERANCE_NS`
  - `Entry { path: RelPath, kind: Kind, meta: Meta }` and `Present { kind: Kind, meta: Meta }`.
  - `PerSide<T> { left: T, right: T }` with `get(Side) -> &T`, `get_mut(Side) -> &mut T` and `new(left, right)`.

- [ ] **Step 1: Create the workspace and write the failing tests**

The repository already exists (`betterfilesync`, working branch `2026-12-15-filesync-engine`): do not run `git init`, and keep the existing `.gitattributes`. Write the workspace `Cargo.toml`, `.gitignore` and the engine crate. Then run `cargo add serde --features derive`, `cargo add thiserror unicode-normalization` and `cargo add --dev tempfile` in `crates/engine`.

```rust
// paths.rs tests
fn key(s: &str) -> Key { RelPath::new(s).key() }
#[test] fn key_ignores_case_and_unicode_form() {
    assert_eq!(key("Photos/Caf\u{e9}.JPG"), key("photos/cafe\u{301}.jpg"));
}
#[test] fn relpath_normalizes_separators() {
    assert_eq!(RelPath::new("\\a\\b\\").as_str(), "a/b");
    assert_eq!(RelPath::new("").as_str(), "");
}
#[test] fn parent_name_depth() {
    let p = RelPath::new("a/b/c.txt");
    assert_eq!(p.parent(), Some(RelPath::new("a/b")));
    assert_eq!((p.name(), p.depth()), ("c.txt", 3));
    assert_eq!(RelPath::new("a").parent(), Some(RelPath::root()));
    assert_eq!(RelPath::root().parent(), None);
}
#[test] fn keys_sort_subtrees_together() {
    let mut ks = vec![key("a b"), key("a/z"), key("a")];
    ks.sort();
    assert_eq!(ks, [key("a"), key("a/z"), key("a b")]);
}
#[test] fn is_within_matches_whole_components() {
    assert!(key("Photos/2024/x.jpg").is_within(&key("photos")));
    assert!(key("a").is_within(&key("a")));
    assert!(!key("Photos2/x").is_within(&key("Photos")));
    assert!(key("anything").is_within(&RelPath::root().key()));
    assert_eq!(key("a/b/c").ancestors().collect::<Vec<_>>(), [key("a/b"), key("a"), key("")]);
}
#[cfg(windows)] #[test] fn long_path_adds_prefix_once() {
    assert_eq!(long_path(Path::new(r"C:\x")), PathBuf::from(r"\\?\C:\x"));
    assert_eq!(long_path(Path::new(r"\\server\share\x")), PathBuf::from(r"\\?\UNC\server\share\x"));
    assert_eq!(long_path(Path::new(r"\\?\C:\x")), PathBuf::from(r"\\?\C:\x"));
}
#[cfg(windows)] #[test] fn to_os_reaches_paths_over_260_chars() {
    let dir = tempfile::tempdir().unwrap();
    let rel = RelPath::new(&vec!["d".repeat(50); 6].join("/")).join("file.txt");
    let p = rel.to_os(dir.path());
    assert!(p.as_os_str().len() > 300);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"x").unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"x");
}

// model.rs tests
fn m(size: u64, secs: i64) -> Meta { Meta { size, mtime_ns: secs * 1_000_000_000, readonly: false, hidden: false } }
#[test] fn same_content_allows_two_seconds() {
    let a = m(10, 1000);
    assert!(a.same_content(&m(10, 1002)));
    assert!(!a.same_content(&Meta { mtime_ns: 1_002_000_000_001, ..a }));
    assert!(!a.same_content(&m(11, 1000)));
}
#[test] fn newer_than_needs_more_than_two_seconds() {
    assert!(m(1, 103).newer_than(&m(1, 100)));
    assert!(!m(1, 102).newer_than(&m(1, 100)));
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine`. Expected: FAIL (types not defined).**

- [ ] **Step 3: Implement `paths.rs` and `model.rs` with the signatures above.**

`Key` stores the folded string. For `Ord`, compare the strings byte by byte with `/` treated as lower than every other character. `to_os` joins the components with `\` onto `long_path(root)`.

- [ ] **Step 4: Run `cargo test -p filesync-engine`. Expected: PASS.**

- [ ] **Step 5: Commit**: `git add -A && git commit -m "engine: workspace, relative paths and core types"`

---

### Task 2: Excludes

**Files:**
- Create: `crates/engine/src/excludes.rs`
- Test: inline tests

**Interfaces:**
- Produces:
  - `DEFAULT_EXCLUDES: &[&str]`: exactly the Global Constraints list.
  - `TMP_SUFFIX = ".filesync-tmp"`.
  - `Excludes::new(always_leave_out: &[String]) -> Excludes`: user entries are trimmed. Entries that are blank or contain `/` or `\` are dropped.
  - `Excludes::is_excluded(&self, name: &str) -> bool`: name of one entry, compared as NFC lowercase. `*` matches any run of characters; every other character is literal.
  - `Excludes::is_tmp(name: &str) -> bool`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn default_list_matches_spec() {
    let ex = Excludes::new(&[]);
    for n in ["$RECYCLE.BIN", "System Volume Information", "Thumbs.db", ".filesync-restore",
              ".~fs0a1b2c3d.filesync-tmp", "x.ffs_db", "x.ffs_tmp", "x.ffs_lock", "@eaDir",
              "#recycle", "#snapshot", "@Recycle", ".@__thumb", ".DS_Store", "._IMG_0001.JPG"] {
        assert!(ex.is_excluded(n), "{n}");
    }
}
#[test] fn matching_ignores_case() {
    let ex = Excludes::new(&[]);
    assert!(ex.is_excluded("thumbs.DB") && ex.is_excluded("SYNC.FFS_DB"));
}
#[test] fn ordinary_names_are_kept() {
    let ex = Excludes::new(&[]);
    for n in ["Thumbs.db.bak", "_IMG.JPG", "recycle", "eaDir", "photo.jpg", "a.filesync-tmp.txt"] {
        assert!(!ex.is_excluded(n), "{n}");
    }
}
#[test] fn user_names_are_literal_except_star() {
    let ex = Excludes::new(&["node_modules".into(), "Photos [2024]".into(), "*.tmp".into(), "  ".into(), "a/b".into()]);
    assert!(ex.is_excluded("Node_Modules") && ex.is_excluded("Photos [2024]") && ex.is_excluded("x.TMP"));
    assert!(!ex.is_excluded("Photos 2") && !ex.is_excluded("a/b") && !ex.is_excluded("b"));
}
#[test] fn tmp_names_are_recognized() {
    assert!(Excludes::is_tmp(".~fs0a1b2c3d.filesync-tmp"));
    assert!(!Excludes::is_tmp("notes.txt"));
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine excludes`. Expected: FAIL.**
- [ ] **Step 3: Implement `excludes.rs`.** The wildcard matcher is hand-written: split the pattern on `*` and match the pieces in order. No glob crate, so names containing `[` or `{` stay literal.
- [ ] **Step 4: Run `cargo test -p filesync-engine excludes`. Expected: PASS.**
- [ ] **Step 5: Commit**: `git commit -am "engine: default and user excludes"` (add the new file first).

---

### Task 3: Scanner

**Files:**
- Create: `crates/engine/src/scan.rs`, `crates/engine/src/platform/mod.rs`, `crates/engine/src/platform/windows.rs`, `crates/engine/tests/support/mod.rs`
- Test: `crates/engine/tests/scan.rs`

**Interfaces:**
- Consumes: `RelPath`, `Key`, `long_path`, `Entry`, `Meta`, `Kind` (Task 1), `Excludes` (Task 2).
- Produces:
  - `Tree { root: PathBuf, entries: BTreeMap<Key, Entry>, blocked: BTreeMap<Key, Blocked>, tmp_leftovers: Vec<RelPath> }` (`Clone`)
    - `blocked_reason(&self, key: &Key) -> Option<&BlockReason>`: returns the reason when the key or any of its ancestors is blocked.
    - `file_count(&self) -> u64`
  - `Blocked { path: RelPath, reason: BlockReason }`
  - `BlockReason { Link, NameClash, Unreadable { detail: String } }`, which derives `PartialEq`.
  - `ScanError { RootUnreachable { detail: String }, Cancelled }`
  - `scan(root: &Path, excludes: &Excludes, progress: &dyn Fn(u64), cancel: &AtomicBool) -> Result<Tree, ScanError>`
  - `platform::is_hidden(&std::fs::Metadata) -> bool`
- Rules:
  - Use `walkdir` with `follow_links(false)`.
  - A symlink or junction, meaning `file_type().is_symlink()` or a reparse point that is a name surrogate, goes to `blocked` with `Link` and is not descended into.
  - Excluded names are skipped together with their subtree. Excluded names that pass `Excludes::is_tmp` are also pushed onto `tmp_leftovers`.
  - If listing a folder fails, the folder keeps its entry and is also blocked as `Unreadable`.
  - If two entries in one folder have the same key, both are removed from `entries`. The key is blocked as `NameClash`, and entries inside it are dropped.
  - A root that is missing, is a file, or can't be listed gives `RootUnreachable`.
  - `progress` gets the running entry count at least every 1,000 entries, and once at the end with the final count.
  - `cancel` is checked between entries.
- Support helpers (`tests/support/mod.rs`, which starts with `#![allow(dead_code)]` because each test binary uses only some helpers; later tasks add submodules declared here), all using `RelPath::to_os`:
  - `T0: i64 = 1_700_000_000`
  - `write_file(root, rel, bytes, mtime_s)`: creates parent folders.
  - `mkdir(root, rel)`, `read(root, rel) -> Vec<u8>`, `mtime_s(root, rel) -> i64`, `key(rel) -> Key`
  - `scan_ok(root) -> Tree`: default excludes, no-op progress, not cancelled.
  - Windows-only: `make_junction(link, target)` (runs `cmd /c mklink /J`).
  - Windows-only: `deny_listing(dir) -> DenyGuard` (runs `icacls <dir> /deny *S-1-1-0:(RD)`; `Drop` runs `icacls <dir> /remove:d *S-1-1-0`).

- [ ] **Step 1: Write the failing tests** in `tests/scan.rs` (`mod support;`):

```rust
#[test] fn scans_files_and_folders_with_metadata() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a/b.txt", b"hello", T0); mkdir(d.path(), "empty");
    let t = scan_ok(d.path());
    assert_eq!(t.entries.len(), 3);
    let e = &t.entries[&key("a/b.txt")];
    assert_eq!((e.kind, e.meta.size, e.meta.mtime_ns), (Kind::File, 5, T0 * 1_000_000_000));
    assert_eq!(t.entries[&key("empty")].kind, Kind::Dir);
}
#[test] fn skips_excluded_names_at_any_depth() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a/Thumbs.db", b"t", T0);
    write_file(d.path(), ".filesync-restore/2026-01-01 00-00-00/x", b"x", T0);
    write_file(d.path(), "a/keep.txt", b"k", T0);
    assert_eq!(scan_ok(d.path()).entries.keys().cloned().collect::<Vec<_>>(), [key("a"), key("a/keep.txt")]);
}
#[test] fn records_leftover_temp_files() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a/.~fs1234abcd.filesync-tmp", b"partial", T0);
    let t = scan_ok(d.path());
    assert_eq!(t.tmp_leftovers, [RelPath::new("a/.~fs1234abcd.filesync-tmp")]);
    assert!(!t.entries.contains_key(&key("a/.~fs1234abcd.filesync-tmp")));
}
#[test] fn missing_or_file_root_is_unreachable() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "f", b"x", T0);
    for root in [d.path().join("nope"), d.path().join("f")] {
        assert!(matches!(scan(&root, &Excludes::new(&[]), &|_| {}, &AtomicBool::new(false)), Err(ScanError::RootUnreachable { .. })));
    }
}
#[cfg(windows)] #[test] fn junctions_are_blocked_not_followed() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "target/x.txt", b"x", T0);
    make_junction(&d.path().join("link"), &d.path().join("target"));
    let t = scan_ok(d.path());
    assert_eq!(t.blocked[&key("link")].reason, BlockReason::Link);
    assert!(!t.entries.contains_key(&key("link/x.txt")));
}
#[test] fn unicode_twins_are_a_name_clash() {               // Review Focus 2
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "Caf\u{e9}.txt", b"1", T0);
    write_file(d.path(), "Cafe\u{301}.txt", b"2", T0);
    let t = scan_ok(d.path());
    assert!(t.entries.is_empty());
    assert_eq!(t.blocked[&key("caf\u{e9}.txt")].reason, BlockReason::NameClash);
}
#[cfg(windows)] #[test] fn unreadable_folder_is_blocked_not_empty() {   // Review Focus 1
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "locked/x.txt", b"x", T0);
    let _g = deny_listing(&d.path().join("locked"));
    let t = scan_ok(d.path());
    assert!(matches!(t.blocked_reason(&key("locked/x.txt")), Some(BlockReason::Unreadable { .. })));
}
#[test] fn reports_progress_and_honours_cancel() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..50 { write_file(d.path(), &format!("f{i}"), b"x", T0); }
    let seen = AtomicU64::new(0);
    scan(d.path(), &Excludes::new(&[]), &|n| { seen.fetch_max(n, Ordering::SeqCst); }, &AtomicBool::new(false)).unwrap();
    assert_eq!(seen.load(Ordering::SeqCst), 50);
    assert!(matches!(scan(d.path(), &Excludes::new(&[]), &|_| {}, &AtomicBool::new(true)), Err(ScanError::Cancelled)));
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine --test scan`. Expected: FAIL.**
- [ ] **Step 3: Implement `scan.rs` and `platform::is_hidden`.** Read `FILE_ATTRIBUTE_HIDDEN` (`0x2`) from `MetadataExt::file_attributes`. Times are converted from `SystemTime` to nanoseconds since the Unix epoch, saturating at the `i64` limits. Run `cargo add walkdir`.
- [ ] **Step 4: Run `cargo test -p filesync-engine --test scan`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: scanner with excludes, links, clashes and unreadable folders`

---

### Task 4: Compare, Mirror and Update

**Files:**
- Create: `crates/engine/src/compare.rs`, `crates/engine/src/state.rs` (types only), `crates/engine/src/testutil.rs`
- Test: inline tests in `compare.rs`

**Interfaces:**
- Consumes: `Tree`, `Blocked`, `BlockReason` (Task 3); model and path types (Task 1).
- Produces (`state`):
  - `PairState { entries: BTreeMap<Key, StateEntry> }` (`Default`)
  - `StateEntry { path: RelPath, kind: Kind, left: Meta, right: Meta }`. An entry means this key was present and in sync on both sides after the last Two-way or Update run.
- Produces (`compare`):
  - `compare(mode: Mode, left: Tree, right: Tree, state: Option<&PairState>) -> Comparison`. It takes the trees by value and moves their entries into items, to save memory.
  - `Comparison { mode: Mode, items: BTreeMap<Key, Item>, had_state: bool, entries: PerSide<u64> }`. `entries` counts each tree's entries, including blocked ones.
  - `Item { path: RelPath, alt: Option<(Side, RelPath)>, left: Option<Present>, right: Option<Present>, action: Action, note: Option<Note> }`.
    - `path` uses the left side's spelling when the left side has the item (Task 5 refines this for Two-way renames).
    - `alt` is `None` unless the two sides spell the path differently (their NFC forms differ). It then holds the side whose spelling differs from `path`, and that side's spelling.
    - `Item::spelling(&self, side: Side) -> &RelPath` returns `alt`'s path for that side, otherwise `path`.
  - `Action { Nothing, Copy(Way), Replace(Way), Remove(Side), RenameCase(Side), KeepBoth }`. `KeepBoth` is produced only by `Selection` (Task 6).
  - `Way { ToRight, ToLeft }` with `source() -> Side` and `target() -> Side`.
  - `Note { ReplacesNewer, NewerOnRight, DeletedOnRight, KindMismatch, Conflict(ConflictKind), Blocked(BlockReason) }`
  - `ConflictKind { BothNew, BothChanged, ChangedAndDeleted { deleted_on: Side }, KindMismatch }`
- Rules: the 6.1 table, plus the following.
  - Folders compare by existence only.
  - When the names differ only by case, so their NFC forms differ, and the content is the same: `RenameCase(Right)`. When the content differs: `Replace`.
  - A file on one side and a folder on the other: Mirror gives `Replace(ToRight)`; Update gives `Nothing` + `KindMismatch`.
  - Update with stored state: a key that is in the state and missing on the right gives `Nothing` + `DeletedOnRight`.
  - A key that is blocked on either side, or lies inside a blocked key, gives `Nothing` + `Blocked(reason)`. This also creates items for the blocked keys themselves.
  - Two-way is stubbed as `todo!()` until Task 5.
- `testutil` (`#[cfg(test)]`):
  - `type Spec = &'static [(&'static str, u64, i64)]`
  - `tree(&[(&str, u64, i64)]) -> Tree` and `tree_owned(&[(String, u64, i64)]) -> Tree`. A trailing `/` means folder. Missing parent folders are added. Times are in seconds.
  - `blocked(Tree, &str, BlockReason) -> Tree`
  - `state_of(&[(&str, u64, i64)]) -> PairState`: the same meta on both sides.
  - `act(&Comparison, &str) -> (Action, Option<Note>)`, `key(&str)`, `m(size, secs) -> Meta`

- [ ] **Step 1: Write the failing tests**

```rust
fn row(mode: Mode, l: Spec, r: Spec, s: Option<Spec>) -> (Action, Option<Note>) {
    let st = s.map(state_of);
    act(&compare(mode, tree(l), tree(r), st.as_ref()), "a")
}
#[test] fn mirror_table() {
    assert_eq!(row(Mode::Mirror, &[("a",1,100)], &[], None), (Action::Copy(Way::ToRight), None));
    assert_eq!(row(Mode::Mirror, &[], &[("a",1,100)], None), (Action::Remove(Side::Right), None));
    assert_eq!(row(Mode::Mirror, &[("a",1,200)], &[("a",2,100)], None), (Action::Replace(Way::ToRight), None));
    assert_eq!(row(Mode::Mirror, &[("a",1,100)], &[("a",2,200)], None), (Action::Replace(Way::ToRight), Some(Note::ReplacesNewer)));
    assert_eq!(row(Mode::Mirror, &[("a",5,100)], &[("a",6,101)], None), (Action::Replace(Way::ToRight), None));
    assert_eq!(row(Mode::Mirror, &[("a",5,100)], &[("a",5,102)], None), (Action::Nothing, None));
}
#[test] fn update_table() {
    let s: Spec = &[("a",1,100)];
    assert_eq!(row(Mode::Update, &[("a",1,100)], &[], None), (Action::Copy(Way::ToRight), None));
    assert_eq!(row(Mode::Update, &[("a",1,100)], &[], Some(s)), (Action::Nothing, Some(Note::DeletedOnRight)));
    assert_eq!(row(Mode::Update, &[("a",2,200)], &[], Some(s)), (Action::Nothing, Some(Note::DeletedOnRight)));
    assert_eq!(row(Mode::Update, &[], &[("a",1,100)], None), (Action::Nothing, None));
    assert_eq!(row(Mode::Update, &[("a",1,200)], &[("a",2,100)], None), (Action::Replace(Way::ToRight), None));
    assert_eq!(row(Mode::Update, &[("a",1,100)], &[("a",2,200)], None), (Action::Nothing, Some(Note::NewerOnRight)));
    assert_eq!(row(Mode::Update, &[("a",5,100)], &[("a",6,101)], None), (Action::Replace(Way::ToRight), None));
}
#[test] fn folders_follow_the_same_rules() {
    assert_eq!(row(Mode::Mirror, &[("a/",0,0)], &[], None), (Action::Copy(Way::ToRight), None));
    assert_eq!(row(Mode::Mirror, &[], &[("a/",0,0)], None), (Action::Remove(Side::Right), None));
    assert_eq!(row(Mode::Update, &[], &[("a/",0,0)], None), (Action::Nothing, None));
    assert_eq!(row(Mode::Mirror, &[("a/",0,100)], &[("a/",0,900)], None), (Action::Nothing, None));
}
#[test] fn mirror_and_update_never_act_on_the_left() {
    let l: Spec = &[("same",1,100), ("new",1,100), ("chg",1,200), ("older",1,100), ("Case",1,100), ("d/x",1,100), ("k",1,100)];
    let r: Spec = &[("same",1,100), ("chg",2,100), ("older",2,200), ("case",1,100), ("gone",1,100), ("e/",0,0), ("k/",0,0)];
    for mode in [Mode::Mirror, Mode::Update] {
        let c = compare(mode, tree(l), tree(r), Some(&state_of(&[("new",1,100)])));
        for it in c.items.values() {
            assert!(!matches!(it.action, Action::Copy(Way::ToLeft) | Action::Replace(Way::ToLeft)
                | Action::Remove(Side::Left) | Action::RenameCase(Side::Left)), "{mode:?} {:?}", it.path);
        }
    }
}
#[test] fn case_only_difference_is_a_rename_to_the_left_spelling() {
    let c = compare(Mode::Mirror, tree(&[("Photo.JPG",1,100)]), tree(&[("photo.jpg",1,100)]), None);
    assert_eq!(act(&c, "photo.jpg"), (Action::RenameCase(Side::Right), None));
    assert_eq!(c.items[&key("photo.jpg")].path.as_str(), "Photo.JPG");
    let c = compare(Mode::Mirror, tree(&[("Photo.JPG",2,200)]), tree(&[("photo.jpg",1,100)]), None);
    assert_eq!(act(&c, "photo.jpg"), (Action::Replace(Way::ToRight), None));
}
#[test] fn unicode_form_difference_is_the_same_file() {
    let c = compare(Mode::Mirror, tree(&[("Caf\u{e9}.txt",1,100)]), tree(&[("Cafe\u{301}.txt",1,100)]), None);
    assert_eq!(act(&c, "caf\u{e9}.txt"), (Action::Nothing, None));
}
#[test] fn kind_mismatch() {
    assert_eq!(row(Mode::Mirror, &[("a",1,100)], &[("a/",0,0)], None), (Action::Replace(Way::ToRight), None));
    assert_eq!(row(Mode::Update, &[("a",1,100)], &[("a/",0,0)], None), (Action::Nothing, Some(Note::KindMismatch)));
}
#[test] fn blocked_folders_leave_both_sides_alone() {                // Review Focus 1
    let l = blocked(tree(&[("a/",0,0)]), "a", BlockReason::Unreadable { detail: "denied".into() });
    let c = compare(Mode::Mirror, l, tree(&[("a/1.txt",1,100), ("a/2.txt",1,100)]), None);
    for p in ["a", "a/1.txt", "a/2.txt"] {
        assert!(matches!(act(&c, p), (Action::Nothing, Some(Note::Blocked(BlockReason::Unreadable { .. })))), "{p}");
    }
}
#[test] fn name_clash_leaves_the_other_side_alone() {             // Review Focus 2
    let c = compare(Mode::Mirror, blocked(tree(&[]), "Caf\u{e9}.txt", BlockReason::NameClash),
                    tree(&[("CAF\u{c9}.txt",1,100)]), None);
    assert_eq!(act(&c, "caf\u{e9}.txt"), (Action::Nothing, Some(Note::Blocked(BlockReason::NameClash))));
}
#[test] fn counts_entries_per_side() {
    let c = compare(Mode::Mirror, tree(&[("d/x",1,100)]), tree(&[]), None);
    assert_eq!((c.entries.left, c.entries.right, c.had_state), (2, 0, false));
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine compare`. Expected: FAIL.**
- [ ] **Step 3: Implement `compare()` for Mirror and Update, the state types, and `testutil`.** Walk both `entries` maps in key order as a merge join.
- [ ] **Step 4: Run `cargo test -p filesync-engine compare`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: compare rules for Mirror and Update`

---

### Task 5: Compare, Two-way

**Files:**
- Modify: `crates/engine/src/compare.rs`
- Test: inline tests

**Interfaces:**
- Consumes: Task 4 types.
- Rules (spec 6.6). For each side, compare its entry with the state entry: New (not in state), Removed (in state, missing), Unchanged (`same_content` with the stored meta for that side), or Changed.

  | Situation | Result |
  |---|---|
  | No state for the key, on one side only | `Copy` toward the other side |
  | Both sides, `same_content` | `Nothing` |
  | Both sides, differ, key not in state | `Conflict(BothNew)` |
  | Left only, state has it, left Unchanged | `Remove(Left)` |
  | Left only, state has it, left Changed | `Conflict(ChangedAndDeleted { deleted_on: Right })` |
  | Right only | mirror image of the two rows above |
  | Both, differ: one side Changed, the other Unchanged | `Replace` toward the unchanged side |
  | Both, differ: otherwise | `Conflict(BothChanged)` |
  | Folder only on one side, state has it | `Remove(that side)` |
  | Folder only on one side, no state | `Copy` |
  | File vs folder | `Conflict(KindMismatch)` |
  | Same content, case differs, state spelling equals one side's | `RenameCase(the other side)` |
  | Same content, case differs, otherwise | `Nothing` |

  With no stored state at all, nothing is ever removed.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn two_way_table() {
    let s: Spec = &[("a",1,100)];
    let t = |l: Spec, r: Spec, st| row(Mode::TwoWay, l, r, st);
    assert_eq!(t(&[("a",1,100)], &[], None), (Action::Copy(Way::ToRight), None));
    assert_eq!(t(&[], &[("a",1,100)], None), (Action::Copy(Way::ToLeft), None));
    assert_eq!(t(&[("a",1,100)], &[("a",2,200)], None), (Action::Nothing, Some(Note::Conflict(ConflictKind::BothNew))));
    assert_eq!(t(&[("a",2,200)], &[("a",1,100)], Some(s)), (Action::Replace(Way::ToRight), None));
    assert_eq!(t(&[("a",1,100)], &[("a",2,200)], Some(s)), (Action::Replace(Way::ToLeft), None));
    assert_eq!(t(&[("a",1,100)], &[], Some(s)), (Action::Remove(Side::Left), None));
    assert_eq!(t(&[], &[("a",1,100)], Some(s)), (Action::Remove(Side::Right), None));
    assert_eq!(t(&[("a",2,200)], &[("a",3,300)], Some(s)), (Action::Nothing, Some(Note::Conflict(ConflictKind::BothChanged))));
    assert_eq!(t(&[("a",2,200)], &[("a",2,201)], Some(s)), (Action::Nothing, None));
    assert_eq!(t(&[("a",2,200)], &[], Some(s)), (Action::Nothing, Some(Note::Conflict(ConflictKind::ChangedAndDeleted { deleted_on: Side::Right }))));
    assert_eq!(t(&[], &[("a",2,200)], Some(s)), (Action::Nothing, Some(Note::Conflict(ConflictKind::ChangedAndDeleted { deleted_on: Side::Left }))));
    assert_eq!(t(&[("a",1,100)], &[("a/",0,0)], Some(s)), (Action::Nothing, Some(Note::Conflict(ConflictKind::KindMismatch))));
}
#[test] fn first_two_way_never_removes() {
    let c = compare(Mode::TwoWay, tree(&[("a",1,100), ("d/x",1,100)]), tree(&[("b",1,100), ("e/",0,0)]), None);
    assert!(c.items.values().all(|i| !matches!(i.action, Action::Remove(_))));
}
#[test] fn new_file_with_state_is_copied() {
    let c = compare(Mode::TwoWay, tree(&[("b",1,100)]), tree(&[]), Some(&state_of(&[("a",1,100)])));
    assert_eq!(act(&c, "b"), (Action::Copy(Way::ToRight), None));
}
#[test] fn deleted_on_both_sides_produces_no_item() {
    let c = compare(Mode::TwoWay, tree(&[]), tree(&[]), Some(&state_of(&[("a",1,100)])));
    assert!(c.items.is_empty());
}
#[test] fn folder_removed_on_one_side_is_removed_on_the_other() {
    let c = compare(Mode::TwoWay, tree(&[("d/",0,0)]), tree(&[]), Some(&state_of(&[("d/",0,0)])));
    assert_eq!(act(&c, "d"), (Action::Remove(Side::Left), None));
}
#[test] fn case_rename_on_one_side_propagates() {
    let c = compare(Mode::TwoWay, tree(&[("photo.jpg",1,100)]), tree(&[("Photo.jpg",1,100)]), Some(&state_of(&[("photo.jpg",1,100)])));
    assert_eq!(act(&c, "photo.jpg"), (Action::RenameCase(Side::Left), None));
    assert_eq!(c.items[&key("photo.jpg")].path.as_str(), "Photo.jpg");
}
```

For the RenameCase test, `Item.path` holds the spelling that wins, here the right side's.

- [ ] **Step 2: Run `cargo test -p filesync-engine compare`. Expected: the new tests FAIL.**
- [ ] **Step 3: Implement the Two-way branch of `compare()`.**
- [ ] **Step 4: Run `cargo test -p filesync-engine compare`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: Two-way compare with stored state`

---

### Task 6: Selection and summary

**Files:**
- Create: `crates/engine/src/selection.rs`, `crates/engine/src/summary.rs`
- Test: inline tests

**Interfaces:**
- Consumes: `Comparison`, `Item`, `Action`, `Note` (Tasks 4–5).
- Produces (`selection`):
  - `Selection { left_out: BTreeSet<Key>, opted_in: BTreeSet<Key>, resolutions: BTreeMap<Key, Resolution> }` (`Default`, serde)
  - `Resolution { KeepLeft, KeepRight, KeepBoth }`
  - `is_left_out(&Key) -> bool` and `is_opted_in(&Key) -> bool`: both check the key and its ancestors.
  - `effective_action(&self, item: &Item) -> Action`:
    - left out gives `Nothing`;
    - `DeletedOnRight` + opted in gives `Copy(ToRight)`;
    - a conflict with a resolution: `KeepLeft`/`KeepRight` make the other side match (Replace, Copy or Remove as needed); `KeepBoth` gives `KeepBoth` only when both sides hold files, otherwise `Nothing`;
    - `KindMismatch` conflicts ignore resolutions;
    - otherwise `item.action`.
  - `set_loose_files(&mut self, cmp: &Comparison, parent: &RelPath, included: bool)`: adds or removes the keys of the files directly inside `parent`.
- Produces (`summary`):
  - `Category { Same, New, Changed, ReplacesNewer, Remove, Conflict, DeletedOnRight, LeftAlone, Skipped }`
  - `category(item: &Item, sel: &Selection) -> Category`. It ignores `left_out`; a conflict stays `Conflict` even when resolved.
  - `Count { files: u64, bytes: u64 }`
  - `Totals { new: Count, changed: Count, remove: Count, same: Count, conflicts: u64 }`. Only files count. Left-out items count nowhere. `changed` includes ReplacesNewer, RenameCase (0 bytes) and resolved conflicts. `conflicts` counts unresolved conflicts only.
  - `Warning { Removes { side: Side, count: u64, first: Vec<RelPath> }, ReplacesNewer { count: u64, first: Vec<RelPath> }, Conflicts { count: u64, first: Vec<RelPath> } }`. `first` holds up to `FIRST_FEW = 3` paths in key order.
  - `Summary { totals: Totals, write_bytes: PerSide<u64>, remove_files: PerSide<u64>, side_files: PerSide<u64>, warnings: Vec<Warning>, deleted_on_right: u64, skipped: Vec<Blocked> }`
    - `write_bytes` sums the source sizes of Copy/Replace/KeepBoth per target side.
    - `side_files` is the number of files on each side.
    - `deleted_on_right` counts DeletedOnRight items that are neither opted in nor left out.
    - `skipped` lists items with `Note::Blocked`.
  - `summarize(cmp: &Comparison, sel: &Selection) -> Summary`
  - `FolderRow { path: RelPath, loose_files: bool, new: u64, changed: u64, remove: u64, conflicts: u64, transfer_bytes: u64, has_subfolders: bool, left_out: bool }`. Counts use files and `item.action`. `left_out` is true when the row or an ancestor is left out.
  - `folder_rows(cmp, sel, parent: &RelPath) -> Vec<FolderRow>`: the child folders in key order, then one `loose_files` row (path = `parent`) when files sit directly in `parent`.
  - `ItemQuery { categories: Vec<Category>, search: String, offset: usize, limit: usize }`. Empty `categories` means everything except `Same`. `search` is a case-insensitive substring of the path.
  - `ItemRow { path, kind: Kind, category: Category, action: Action, note: Option<Note>, included: bool, left: Option<Meta>, right: Option<Meta> }`. `included` is false when the item is left out, or is DeletedOnRight and not opted in.
  - `query_items(cmp, sel, q: &ItemQuery) -> (Vec<ItemRow>, usize)`: one page plus the total number of matches. Files and folders both appear.

- [ ] **Step 1: Write the failing tests**

```rust
fn base() -> Comparison {
    compare(Mode::Mirror,
        tree(&[("new.txt",10,100), ("chg.txt",20,200), ("same.txt",5,100)]),
        tree(&[("chg.txt",15,100), ("same.txt",5,100), ("old.txt",7,100)]), None)
}
#[test] fn totals_count_files_and_bytes() {
    let s = summarize(&base(), &Selection::default());
    assert_eq!(s.totals.new, Count { files: 1, bytes: 10 });
    assert_eq!(s.totals.changed, Count { files: 1, bytes: 20 });
    assert_eq!(s.totals.remove, Count { files: 1, bytes: 7 });
    assert_eq!(s.totals.same, Count { files: 1, bytes: 5 });
    assert_eq!((s.write_bytes.right, s.remove_files.right, s.side_files.left, s.side_files.right), (30, 1, 3, 3));
}
#[test] fn leaving_out_a_folder_removes_it_from_totals() {
    let c = compare(Mode::Mirror, tree(&[("a/1",10,100), ("b/1",10,100)]), tree(&[]), None);
    let mut sel = Selection::default(); sel.left_out.insert(key("A"));
    let s = summarize(&c, &sel);
    assert_eq!((s.totals.new.files, s.write_bytes.right), (1, 10));
}
#[test] fn removal_warning_names_the_first_three() {
    let c = compare(Mode::Mirror, tree(&[("k",1,1)]), tree(&[("k",1,1),("r1",1,1),("r2",1,1),("r3",1,1),("r4",1,1),("r5",1,1)]), None);
    assert_eq!(summarize(&c, &Selection::default()).warnings, [Warning::Removes { side: Side::Right, count: 5,
        first: vec![RelPath::new("r1"), RelPath::new("r2"), RelPath::new("r3")] }]);
}
#[test] fn replacing_a_newer_file_warns_and_counts_as_changed() {
    let c = compare(Mode::Mirror, tree(&[("a",1,100)]), tree(&[("a",2,200)]), None);
    let s = summarize(&c, &Selection::default());
    assert_eq!(s.warnings, [Warning::ReplacesNewer { count: 1, first: vec![RelPath::new("a")] }]);
    assert_eq!(s.totals.changed.files, 1);
}
#[test] fn conflicts_warn_and_count() {
    let c = compare(Mode::TwoWay, tree(&[("a",1,100)]), tree(&[("a",2,200)]), None);
    let s = summarize(&c, &Selection::default());
    assert_eq!(s.totals.conflicts, 1);
    assert_eq!(s.warnings, [Warning::Conflicts { count: 1, first: vec![RelPath::new("a")] }]);
}
#[test] fn resolutions_choose_the_action() {
    let both = compare(Mode::TwoWay, tree(&[("a",1,100)]), tree(&[("a",2,200)]), None);
    let gone = compare(Mode::TwoWay, tree(&[("a",2,200)]), tree(&[]), Some(&state_of(&[("a",1,100)])));
    let kind = compare(Mode::TwoWay, tree(&[("a",1,100)]), tree(&[("a/",0,0)]), Some(&state_of(&[("a",1,100)])));
    let eff = |c: &Comparison, r| { let mut s = Selection::default(); s.resolutions.insert(key("a"), r); s.effective_action(&c.items[&key("a")]) };
    assert_eq!(eff(&both, Resolution::KeepLeft), Action::Replace(Way::ToRight));
    assert_eq!(eff(&both, Resolution::KeepRight), Action::Replace(Way::ToLeft));
    assert_eq!(eff(&both, Resolution::KeepBoth), Action::KeepBoth);
    assert_eq!(eff(&gone, Resolution::KeepLeft), Action::Copy(Way::ToRight));
    assert_eq!(eff(&gone, Resolution::KeepRight), Action::Remove(Side::Left));
    assert_eq!(eff(&gone, Resolution::KeepBoth), Action::Nothing);
    assert_eq!(eff(&kind, Resolution::KeepLeft), Action::Nothing);
}
#[test] fn deleted_on_right_is_an_opt_in() {
    let c = compare(Mode::Update, tree(&[("a",1,100)]), tree(&[]), Some(&state_of(&[("a",1,100)])));
    let mut sel = Selection::default();
    let s = summarize(&c, &sel);
    assert_eq!((s.deleted_on_right, s.totals.new.files), (1, 0));
    sel.opted_in.insert(key("a"));
    let s = summarize(&c, &sel);
    assert_eq!((s.deleted_on_right, s.totals.new.files), (0, 1));
    sel.left_out.insert(key("a"));
    assert_eq!(sel.effective_action(&c.items[&key("a")]), Action::Nothing);
}
#[test] fn folder_rows_group_loose_files() {
    let c = compare(Mode::Mirror, tree(&[("a/x",1,100), ("a/y",2,100), ("b/z",3,100), ("b/sub/w",1,100), ("top.txt",4,100), ("same/s",1,100)]),
                    tree(&[("same/s",1,100)]), None);
    let rows = folder_rows(&c, &Selection::default(), &RelPath::root());
    assert_eq!(rows.iter().map(|r| (r.path.as_str(), r.loose_files, r.new, r.transfer_bytes, r.has_subfolders)).collect::<Vec<_>>(),
               [("a", false, 2, 3, false), ("b", false, 2, 4, true), ("same", false, 0, 0, false), ("", true, 1, 4, false)]);
    let mut sel = Selection::default(); sel.left_out.insert(key("b"));
    assert!(folder_rows(&c, &sel, &RelPath::new("b")).iter().all(|r| r.left_out));
    sel.set_loose_files(&c, &RelPath::root(), false);
    assert!(sel.is_left_out(&key("top.txt")) && !sel.is_left_out(&key("a/x")));
    sel.set_loose_files(&c, &RelPath::root(), true);
    assert!(!sel.is_left_out(&key("top.txt")));
}
#[test] fn query_filters_searches_and_pages() {
    let names: Vec<(String, u64, i64)> = (0..10).map(|i| (format!("f{i}"), 1, 100)).chain([("same".to_string(), 1, 100)]).collect();
    let c = compare(Mode::Mirror, tree_owned(&names), tree(&[("same",1,100)]), None);
    let q = |categories: Vec<Category>, search: &str, offset, limit|
        query_items(&c, &Selection::default(), &ItemQuery { categories, search: search.into(), offset, limit });
    assert_eq!(q(vec![], "", 0, 100).1, 10);
    let (rows, total) = q(vec![Category::New], "F1", 0, 5);
    assert_eq!((rows.len(), total, rows[0].path.as_str()), (1, 1, "f1"));
    let (rows, total) = q(vec![], "", 5, 3);
    assert_eq!((rows[0].path.as_str(), rows.len(), total), ("f5", 3, 10));
    assert_eq!(q(vec![Category::Same], "", 0, 10).1, 1);
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine summary selection`. Expected: FAIL.**
- [ ] **Step 3: Implement `selection.rs` and `summary.rs`.** For `folder_rows`, use a `BTreeMap::range` over each child's subtree, which is contiguous thanks to `Key`'s ordering.
- [ ] **Step 4: Run `cargo test -p filesync-engine`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: selection, totals, warnings, folder rows and file query`

---

### Task 7: Guard rails

**Files:**
- Create: `crates/engine/src/guards.rs`
- Test: inline tests

**Interfaces:**
- Consumes: `Comparison`, `Summary`, `PerSide`.
- Produces:
  - `Guard { EmptySourceMirror, NotEnoughSpace { side: Side, need: u64, free: u64 }, LargeRemoval { side: Side, count: u64, of: u64 } }`, which derives `PartialEq`.
  - `Guard::is_blocking(&self) -> bool`: false only for `LargeRemoval`, which needs confirmation instead.
  - `LARGE_REMOVAL_FILES: u64 = 1_000`
  - `check_guards(cmp: &Comparison, sum: &Summary, free: PerSide<u64>) -> Vec<Guard>`
- Rules:
  - `EmptySourceMirror`: mode is Mirror, `cmp.entries.left == 0` and `sum.side_files.right > 0`.
  - `NotEnoughSpace`: `write_bytes[side] > free[side]`.
  - `LargeRemoval`: `remove_files[side] > 1_000` or `remove_files[side] * 4 > side_files[side]`.
  - Overlap is checked earlier, in `Engine::compare` (Task 14).

- [ ] **Step 1: Write the failing tests**

```rust
fn files(prefix: &str, n: usize) -> Vec<(String, u64, i64)> { (0..n).map(|i| (format!("{prefix}{i}"), 1, 100)).collect() }
fn guards(c: &Comparison, free: u64) -> Vec<Guard> { check_guards(c, &summarize(c, &Selection::default()), PerSide::new(free, free)) }
fn mirror(l: &[(String,u64,i64)], r: &[(String,u64,i64)]) -> Comparison { compare(Mode::Mirror, tree_owned(l), tree_owned(r), None) }
#[test] fn mirror_from_empty_source_is_blocked() {
    let c = compare(Mode::Mirror, tree(&[]), tree(&[("a",1,100)]), None);
    assert_eq!(guards(&c, u64::MAX), [Guard::EmptySourceMirror]);
    assert!(Guard::EmptySourceMirror.is_blocking());
    assert!(guards(&compare(Mode::Update, tree(&[]), tree(&[("a",1,100)]), None), u64::MAX).is_empty());
    assert!(guards(&compare(Mode::Mirror, tree(&[]), tree(&[]), None), u64::MAX).is_empty());
}
#[test] fn more_than_1000_removals_need_confirmation() {
    let keep = files("k", 9_000);
    let r = |extra| keep.iter().cloned().chain(files("x", extra)).collect::<Vec<_>>();
    assert!(guards(&mirror(&keep, &r(1_000)), u64::MAX).is_empty());
    assert_eq!(guards(&mirror(&keep, &r(1_001)), u64::MAX), [Guard::LargeRemoval { side: Side::Right, count: 1_001, of: 10_001 }]);
}
#[test] fn removing_more_than_a_quarter_needs_confirmation() {
    let r = |k, x| files("k", k).into_iter().chain(files("x", x)).collect::<Vec<_>>();
    assert!(guards(&mirror(&files("k", 6), &r(6, 2)), u64::MAX).is_empty());
    let g = guards(&mirror(&files("k", 5), &r(5, 3)), u64::MAX);
    assert_eq!(g, [Guard::LargeRemoval { side: Side::Right, count: 3, of: 8 }]);
    assert!(!g[0].is_blocking());
}
#[test] fn left_out_removals_do_not_count() {
    let c = compare(Mode::Mirror, tree(&[("k",1,1)]), tree(&[("k",1,1), ("old/1",1,1), ("old/2",1,1)]), None);
    let mut sel = Selection::default(); sel.left_out.insert(key("old"));
    assert!(check_guards(&c, &summarize(&c, &sel), PerSide::new(u64::MAX, u64::MAX)).is_empty());
}
#[test] fn not_enough_space_blocks_per_side() {
    let c = compare(Mode::Mirror, tree(&[("a",30,100)]), tree(&[]), None);
    assert_eq!(guards(&c, 29), [Guard::NotEnoughSpace { side: Side::Right, need: 30, free: 29 }]);
    assert!(guards(&c, 30).is_empty());
    let c = compare(Mode::TwoWay, tree(&[("a",10,100)]), tree(&[("b",20,100)]), None);
    assert_eq!(guards(&c, 15), [Guard::NotEnoughSpace { side: Side::Left, need: 20, free: 15 }]);
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine guards`. Expected: FAIL.**
- [ ] **Step 3: Implement `guards.rs`.**
- [ ] **Step 4: Run `cargo test -p filesync-engine guards`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: guard rails`

---

### Task 8: Plan builder

**Files:**
- Create: `crates/engine/src/plan.rs`
- Test: inline tests

**Interfaces:**
- Consumes: `Comparison`, `Selection::effective_action` (Task 6).
- Produces:
  - `Plan { ops: Vec<Op>, bytes_total: u64 }`
  - `Op { id: usize, key: Key, kind: OpKind }`, where `id` is the op's index in `ops`.
  - `OpKind`:
    - `Rename { on: Side, from: RelPath, to: RelPath }`
    - `Remove { on: Side, path: RelPath, kind: Kind }`
    - `CreateDir { on: Side, path: RelPath }`
    - `Copy { from: Side, path: RelPath, replace: Option<RelPath>, expect: Meta }`. A copy writes to `from.other()`. `path` is the final name in the source's spelling. `replace` is the target's spelling at compare time, when a target existed. `expect` is the source's meta at compare time.
  - `OpKind::target_side(&self) -> Side`
  - `impl Display for OpKind`. The log reuses these exact formats:
    - `rename R photo.jpg -> Photo.JPG`
    - `remove R old/` (a trailing `/` for folders)
    - `mkdir R new`
    - `copy L->R a.txt (replace)`
  - `PlanOptions { labels: PerSide<String> }`: the device names, used in "Keep both" names.
  - `build_plan(cmp: &Comparison, sel: &Selection, opts: &PlanOptions) -> Plan`
  - `keep_both_name(path: &RelPath, label: &str, taken: &dyn Fn(&Key) -> bool) -> RelPath`. It produces `stem (from LABEL).ext`, then `stem (from LABEL 2).ext`, and so on. It splits the name like `Path::file_stem`/`extension`, so `.bashrc` has no extension.
- Expansion (each side's spelling comes from `Item::spelling`: `Rename.from` is the target side's current spelling, `Copy.path` the source side's, `Copy.replace` the target side's):
  - Copy and Replace become `Copy`, plus `CreateDir` when the item is a folder.
  - Remove becomes `Remove`.
  - A Mirror kind mismatch becomes a `Remove` of the right entry followed by a `Copy` (with `replace: None`, since the target was removed) or `CreateDir`.
  - `KeepBoth` becomes three ops: rename the right copy to `keep_both_name(..., labels.right, taken)`, where `taken` is true for keys in `cmp.items`; copy that renamed file to the left (`expect` = the right meta); copy the left file to the right with `replace: None`.
- Phase order:
  1. Renames, shallowest first.
  2. Removes, deepest first, then by key.
  3. CreateDir, shallowest first.
  4. Copies, by key.

  `bytes_total` sums the `expect.size` of every Copy.

- [ ] **Step 1: Write the failing tests**

```rust
fn opts() -> PlanOptions { PlanOptions { labels: PerSide::new("This PC".into(), "HOMENAS".into()) } }
fn lines(p: &Plan) -> Vec<String> { p.ops.iter().map(|o| o.kind.to_string()).collect() }
#[test] fn ops_follow_phase_order() {
    let l = tree(&[("Photo.JPG",1,100), ("new/n.txt",3,100), ("a.txt",2,200)]);
    let r = tree(&[("photo.jpg",1,100), ("old/sub/f",1,100), ("a.txt",1,100)]);
    let p = build_plan(&compare(Mode::Mirror, l, r, None), &Selection::default(), &opts());
    assert_eq!(lines(&p), ["rename R photo.jpg -> Photo.JPG", "remove R old/sub/f", "remove R old/sub/", "remove R old/",
                           "mkdir R new", "copy L->R a.txt (replace)", "copy L->R new/n.txt"]);
    assert_eq!(p.bytes_total, 5);
    assert!(p.ops.iter().enumerate().all(|(i, o)| o.id == i));
}
#[test] fn mirror_kind_mismatch_removes_then_copies() {
    let p = build_plan(&compare(Mode::Mirror, tree(&[("x",1,100)]), tree(&[("x/inner",1,100)]), None), &Selection::default(), &opts());
    assert_eq!(lines(&p), ["remove R x/inner", "remove R x/", "copy L->R x"]);
}
#[test] fn left_out_and_unresolved_items_produce_no_ops() {
    let c = compare(Mode::TwoWay, tree(&[("a",1,100), ("d/x",1,100)]), tree(&[("a",2,200)]), None);
    let mut sel = Selection::default(); sel.left_out.insert(key("d"));
    assert!(build_plan(&c, &sel, &opts()).ops.is_empty());
}
#[test] fn keep_both_renames_then_copies_both_ways() {
    let c = compare(Mode::TwoWay, tree(&[("a.txt",1,100)]), tree(&[("a.txt",2,200)]), None);
    let mut sel = Selection::default(); sel.resolutions.insert(key("a.txt"), Resolution::KeepBoth);
    let p = build_plan(&c, &sel, &opts());
    assert_eq!(lines(&p), ["rename R a.txt -> a (from HOMENAS).txt", "copy R->L a (from HOMENAS).txt", "copy L->R a.txt"]);
    assert!(matches!(&p.ops[1].kind, OpKind::Copy { expect, .. } if *expect == m(2,200)));
}
#[test] fn keep_both_names_avoid_taken_names() {
    let taken = |k: &Key| *k == key("a (from HOMENAS).txt");
    assert_eq!(keep_both_name(&RelPath::new("d/a.txt"), "HOMENAS", &|_| false).as_str(), "d/a (from HOMENAS).txt");
    assert_eq!(keep_both_name(&RelPath::new("a.txt"), "HOMENAS", &taken).as_str(), "a (from HOMENAS 2).txt");
    assert_eq!(keep_both_name(&RelPath::new("Makefile"), "HOMENAS", &|_| false).as_str(), "Makefile (from HOMENAS)");
    assert_eq!(keep_both_name(&RelPath::new(".bashrc"), "HOMENAS", &|_| false).as_str(), ".bashrc (from HOMENAS)");
}
#[test] fn mirror_and_update_plans_never_target_the_left() {
    let l = tree(&[("same",1,100), ("new",1,100), ("chg",1,200), ("Case",1,100), ("x",1,100)]);
    let r = tree(&[("same",1,100), ("chg",2,100), ("case",1,100), ("gone",1,100), ("x/y",1,100)]);
    for mode in [Mode::Mirror, Mode::Update] {
        let p = build_plan(&compare(mode, l.clone(), r.clone(), None), &Selection::default(), &opts());
        assert!(p.ops.iter().all(|o| o.kind.target_side() == Side::Right), "{mode:?}");
    }
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine plan`. Expected: FAIL.**
- [ ] **Step 3: Implement `plan.rs`.**
- [ ] **Step 4: Run `cargo test -p filesync-engine plan`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: ordered sync plan with keep-both`

---

### Task 9: File operations and the restore folder

**Files:**
- Create: `crates/engine/src/fs.rs`, `crates/engine/src/restore.rs`
- Modify: `crates/engine/src/platform/mod.rs`, `crates/engine/src/platform/windows.rs`, `crates/engine/tests/support/mod.rs`
- Test: `crates/engine/tests/fs.rs`, `crates/engine/tests/restore.rs`

**Interfaces:**
- Consumes: `RelPath::to_os`, `long_path`, `Meta`, `Kind`.
- Produces (`fs`):
  - The `Fs` trait (`Send + Sync`). Every path is absolute and passed through `long_path`.
    - `stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>>`: `None` when missing; links are not followed.
    - `copy_to_tmp(&self, src: &Path, tmp: &Path, on_bytes: &mut dyn FnMut(u64) -> bool) -> io::Result<()>`:
      - creates `tmp` with `create_new` and copies in 4 MiB chunks;
      - `on_bytes(chunk_len)` returning false stops the copy with `ErrorKind::Interrupted`;
      - then sets the modification time from `src` and calls `sync_all`.
    - `rename(&self, from: &Path, to: &Path) -> io::Result<()>`: never replaces an existing `to` (`AlreadyExists`); a case-only change of the same entry is allowed.
    - `create_dir_all(&self, p: &Path) -> io::Result<()>`
    - `remove_empty_dir(&self, p: &Path) -> io::Result<()>`: `DirectoryNotEmpty` when not empty.
    - `remove_file(&self, p: &Path) -> io::Result<()>`: used only for the engine's own temporary files.
    - `set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()>`
    - `reachable(&self, root: &Path) -> bool`
  - `RealFs`, which implements `Fs` (`Default`, `Clone`).
  - `tmp_name() -> String`: `.~fs` + 8 random hex digits + `.filesync-tmp`.
  - `ProblemKind { SourceChanged, InUse, AccessDenied, VerifyFailed, NotEmpty, InTheWay, DiskFull, Other }` (serde, `PartialEq`)
- Produces (`platform`, Windows implementation):
  - `rename_no_replace(from, to) -> io::Result<()>`: `MoveFileExW` with no flags.
  - `set_attributes(path, readonly, hidden) -> io::Result<()>`: `GetFileAttributesW`/`SetFileAttributesW`.
  - `classify(&io::Error) -> ProblemKind`:
    - OS errors 32 and 33 → `InUse`
    - `PermissionDenied` → `AccessDenied`
    - `StorageFull`/`QuotaExceeded` → `DiskFull`
    - `DirectoryNotEmpty` → `NotEmpty`
    - everything else → `Other`
- Produces (`restore`):
  - `RESTORE_DIR = ".filesync-restore"`, `RETENTION_DAYS: i64 = 30`
  - `run_folder_name(t: DateTime<Local>) -> String`, giving for example `"2026-12-15 14-03-27"`.
  - `RestoreBin::new(root: &Path, started: DateTime<Local>) -> RestoreBin`. It is `Sync` and creates its run folder lazily, on the first stash. If that name already exists it uses `"<name> (2)"`, `(3)`, and so on. On creation it marks `.filesync-restore` hidden, ignoring any error.
  - `stash_file(&self, fs: &dyn Fs, rel: &RelPath) -> io::Result<()>`: moves the file to `<run>\<rel>`, creating parent folders. If that name is taken it uses `stem (2).ext`.
  - `stash_empty_dir(&self, fs: &dyn Fs, rel: &RelPath) -> io::Result<()>`: creates `<run>\<rel>`, then `remove_empty_dir` on the original.
  - `run_dir(&self) -> Option<PathBuf>`
  - `purge_expired(root: &Path, now: DateTime<Local>) -> io::Result<u32>`:
    - parses the first 19 characters of each run folder's name as `%Y-%m-%d %H-%M-%S`;
    - deletes folders strictly older than 30 days, after clearing read-only attributes;
    - leaves folders it can't parse alone;
    - returns the number deleted.
- Support additions:
  - `restore_files(root) -> Vec<String>`: files under the single run folder, relative to it, sorted.
  - `restored(root, rel) -> PathBuf`
  - `tmp_files(root) -> Vec<PathBuf>`
  - `set_attrs(root, rel, ro, hidden)` and `attrs(root, rel) -> (bool, bool)`
  - Windows-only: `lock_file(path) -> File` (opened with `share_mode(0)`).

- [ ] **Step 1: Write the failing tests**

```rust
// tests/fs.rs
#[test] fn rename_never_replaces_an_existing_file() {
    let d = tempfile::tempdir().unwrap(); write_file(d.path(), "a", b"A", T0); write_file(d.path(), "b", b"B", T0);
    let e = RealFs.rename(&d.path().join("a"), &d.path().join("b")).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!((read(d.path(), "a"), read(d.path(), "b")), (b"A".to_vec(), b"B".to_vec()));
}
#[test] fn rename_can_change_only_letter_case_and_moves_read_only_files() {
    let d = tempfile::tempdir().unwrap(); write_file(d.path(), "photo.jpg", b"p", T0); set_attrs(d.path(), "photo.jpg", true, false);
    RealFs.rename(&d.path().join("photo.jpg"), &d.path().join("Photo.jpg")).unwrap();
    assert_eq!(std::fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>(), ["Photo.jpg"]);
}
#[test] fn copy_to_tmp_copies_bytes_and_time() {
    let d = tempfile::tempdir().unwrap(); write_file(d.path(), "src", &vec![7u8; 9_000_000], T0);
    let mut seen = 0;
    RealFs.copy_to_tmp(&d.path().join("src"), &d.path().join("t.filesync-tmp"), &mut |n| { seen += n; true }).unwrap();
    assert_eq!((seen, read(d.path(), "t.filesync-tmp").len() as u64, mtime_s(d.path(), "t.filesync-tmp")), (9_000_000, 9_000_000, T0));
    assert!(RealFs.copy_to_tmp(&d.path().join("src"), &d.path().join("t.filesync-tmp"), &mut |_| true).is_err());
    let e = RealFs.copy_to_tmp(&d.path().join("src"), &d.path().join("u.filesync-tmp"), &mut |_| false).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::Interrupted);
}
#[test] fn attributes_round_trip_and_stat() {
    let d = tempfile::tempdir().unwrap(); write_file(d.path(), "f", b"x", T0);
    RealFs.set_attributes(&d.path().join("f"), true, true).unwrap();
    let (kind, meta) = RealFs.stat(&d.path().join("f")).unwrap().unwrap();
    assert_eq!((kind, meta.readonly, meta.hidden, meta.size), (Kind::File, true, true, 1));
    assert!(RealFs.stat(&d.path().join("missing")).unwrap().is_none());
}
#[cfg(windows)] #[test] fn locked_file_is_classified_in_use() {
    let d = tempfile::tempdir().unwrap(); write_file(d.path(), "f", b"x", T0);
    let _lock = lock_file(&d.path().join("f"));
    let e = RealFs.copy_to_tmp(&d.path().join("f"), &d.path().join("t.filesync-tmp"), &mut |_| true).unwrap_err();
    assert_eq!(platform::classify(&e), ProblemKind::InUse);
}
#[test] fn tmp_names_match_the_exclude_pattern() {
    let n = tmp_name();
    assert!(Excludes::is_tmp(&n) && n.starts_with(".~fs") && n.len() == ".~fs".len() + 8 + ".filesync-tmp".len());
}

// tests/restore.rs
fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Local> { Local.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap() }
#[test] fn stash_moves_into_a_dated_hidden_run_folder() {
    let d = tempfile::tempdir().unwrap(); write_file(d.path(), "a/b.txt", b"old", T0);
    let bin = RestoreBin::new(d.path(), at(2026,12,15,14,3,27));
    assert!(bin.run_dir().is_none());
    bin.stash_file(&RealFs, &RelPath::new("a/b.txt")).unwrap();
    assert!(!d.path().join("a/b.txt").exists());
    assert_eq!(std::fs::read(d.path().join(".filesync-restore/2026-12-15 14-03-27/a/b.txt")).unwrap(), b"old");
    assert!(attrs(d.path(), ".filesync-restore").1);
}
#[test] fn run_folder_and_file_name_collisions_get_numbers() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "x", b"1", T0);
    RestoreBin::new(d.path(), at(2026,12,15,14,3,27)).stash_file(&RealFs, &RelPath::new("x")).unwrap();
    let bin = RestoreBin::new(d.path(), at(2026,12,15,14,3,27));
    write_file(d.path(), "x", b"2", T0); bin.stash_file(&RealFs, &RelPath::new("x")).unwrap();
    write_file(d.path(), "x", b"3", T0); bin.stash_file(&RealFs, &RelPath::new("x")).unwrap();
    let run = d.path().join(".filesync-restore/2026-12-15 14-03-27 (2)");
    assert_eq!((std::fs::read(run.join("x")).unwrap(), std::fs::read(run.join("x (2)")).unwrap()), (b"2".to_vec(), b"3".to_vec()));
}
#[test] fn empty_folders_and_long_paths_can_be_stashed() {
    let d = tempfile::tempdir().unwrap();
    let long = format!("{}/f.txt", vec!["d".repeat(60); 4].join("/"));
    write_file(d.path(), &long, b"x", T0); mkdir(d.path(), "e/f");
    let bin = RestoreBin::new(d.path(), at(2026,12,15,14,3,27));
    bin.stash_file(&RealFs, &RelPath::new(&long)).unwrap();
    bin.stash_empty_dir(&RealFs, &RelPath::new("e/f")).unwrap();
    bin.stash_empty_dir(&RealFs, &RelPath::new("e")).unwrap();
    assert!(!d.path().join("e").exists());
    assert_eq!(restore_files(d.path()), [long]);
}
#[test] fn purge_deletes_only_run_folders_older_than_30_days() {
    let d = tempfile::tempdir().unwrap();
    for name in ["2026-11-15 10-00-00", "2026-11-15 10-00-01", "my notes"] { write_file(d.path(), &format!(".filesync-restore/{name}/f"), b"x", T0); }
    set_attrs(d.path(), ".filesync-restore/2026-11-15 10-00-00/f", true, false);
    assert_eq!(purge_expired(d.path(), at(2026,12,15,10,0,1)).unwrap(), 1);
    let left: Vec<_> = std::fs::read_dir(d.path().join(".filesync-restore")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["2026-11-15 10-00-01", "my notes"]);
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine --test fs --test restore`. Expected: FAIL.**
- [ ] **Step 3: Implement the code.** Run `cargo add chrono fastrand` and `cargo add windows --features Win32_Foundation,Win32_Storage_FileSystem` (add more features as later tasks need them). `RealFs::copy_to_tmp` uses `File::set_modified` before `sync_all`. `RealFs::reachable` is `std::fs::metadata(root).map(|m| m.is_dir()).unwrap_or(false)`.
- [ ] **Step 4: Run `cargo test -p filesync-engine --test fs --test restore`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: Fs layer, no-replace rename and restore folder`

---

### Task 10: Executor, safety steps

**Files:**
- Create: `crates/engine/src/exec.rs`, `crates/engine/tests/support/run.rs`, `crates/engine/tests/support/fakes.rs`
- Test: `crates/engine/tests/exec.rs`

**Interfaces:**
- Consumes: `Plan`, `OpKind` (Task 8); `Fs`, `ProblemKind`, `tmp_name` (Task 9); `RestoreBin` (Task 9); `platform::classify`.
- Produces:
  - `ExecOptions { parallel_copies: usize, retry_every: Duration }`, with `Default` = 4 and 5 s.
  - `Control`: atomics only, `Default`. Methods: `pause()`, `resume()`, `cancel()`, `retry_now()`, `is_paused()`, `is_cancelled()`.
  - `Event`:
    - `Started { ops: usize, bytes_total: u64 }`
    - `OpStarted { op: usize, path: RelPath }`
    - `Bytes { done: u64 }`, a running total for the whole run
    - `OpFinished { op: usize, outcome: OpOutcome }`
    - `ConnectionLost { side: Side }`, `ConnectionBack { side: Side }`
    - `Paused`, `Resumed`
    - `Finished { end: RunEnd }`
  - `EventSink: Send + Sync { fn emit(&self, e: Event); }` and `NullSink`.
  - `OpOutcome { Done, Skipped { kind: ProblemKind, detail: String }, NotRun }` (`Clone`, `PartialEq`)
  - `RunEnd { Completed, Cancelled, DiskFull { side: Side } }` (`PartialEq`)
  - `RunReport { outcomes: Vec<OpOutcome>, end: RunEnd, bytes_copied: u64, restore_dirs: PerSide<Option<PathBuf>>, started: DateTime<Local>, finished: DateTime<Local>, log_path: Option<PathBuf> }`, indexed by op id.
  - `RunReport::counts(&self, plan: &Plan) -> DoneCounts { copied, replaced, removed, renamed, skipped }`. `skipped` excludes `NotEmpty`.
  - `RunReport::problems(&self, plan: &Plan) -> Vec<(RelPath, ProblemKind, String)>`, also excluding `NotEmpty`.
  - `execute(plan: &Plan, roots: &PerSide<PathBuf>, fs: &dyn Fs, bins: &PerSide<RestoreBin>, opts: &ExecOptions, control: &Control, sink: &dyn EventSink) -> RunReport`. In this task, ops run one at a time and `Control` is not yet honoured (Task 11).
- **Copy op**, in this exact order. This algorithm is the heart of the spec's 6.4. Any failure removes the temporary file (best effort) and classifies the error.
  1. `stat` the source. If it isn't a file with meta equal to `expect` (size and `mtime_ns` exactly), the outcome is `Skipped(SourceChanged)`.
  2. `create_dir_all` the target's parent.
  3. `copy_to_tmp(src, parent/tmp_name())`, emitting `Bytes`.
  4. `stat` the source again. If it changed: remove the temporary file, `Skipped(SourceChanged)`.
  5. `stat` the temporary file. If its size isn't `expect.size`, or its time isn't within 2 s: remove it, `Skipped(VerifyFailed)`.
  6. If a target exists at `replace.unwrap_or(path)`: if it's a folder, remove the temporary file and give `Skipped(InTheWay)`; if it's a file, `stash_file` it.
  7. `rename(tmp, path)`. On `AlreadyExists`, stash whatever is at `path` and retry once.
  8. `set_attributes(path, expect.readonly, expect.hidden)`.
- **Remove op**:
  - missing → `Done`;
  - a file → `stash_file`;
  - a folder → `stash_empty_dir`; `DirectoryNotEmpty` gives `Skipped(NotEmpty)`.
- **Rename op**: `fs.rename`.
- **CreateDir op**: `create_dir_all`.
- Support:
  - `run.rs`:
    - `plan_for(l, r, mode, sel, state) -> (Comparison, Plan)`: uses `scan_ok`, `compare` and `build_plan` with the labels "This PC"/"HOMENAS".
    - `exec(l, r, plan, fs, opts, control, sink) -> RunReport`: builds `RestoreBin`s with `Local::now()`.
    - `sync_simple(l, r, mode) -> RunReport`
    - `state_from_scan(l, r) -> PairState`: the keys present on both sides with `same_content`.
    - `Recorder`: an `EventSink` that stores events and calls an optional `Box<dyn Fn(&Event) + Send + Sync>` hook.
  - `fakes.rs`: `HookFs { inner: RealFs, after_copy: Box<dyn Fn(&Path) + Send + Sync> }`, which runs `after_copy(src)` right after the inner `copy_to_tmp`.

- [ ] **Step 1: Write the failing tests**

```rust
fn dirs() -> (TempDir, TempDir) { (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()) }
#[test] fn mirror_copies_with_times_and_keeps_old_versions_restorable() {
    let (l, r) = dirs();
    write_file(l.path(), "new.txt", b"new", T0); write_file(l.path(), "chg.txt", b"v2", T0 + 100);
    write_file(r.path(), "chg.txt", b"v1", T0);  write_file(r.path(), "old.txt", b"old", T0);
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    let rep = exec(l.path(), r.path(), &plan, &RealFs, &ExecOptions::default(), &Control::default(), &NullSink);
    assert_eq!(rep.end, RunEnd::Completed);
    assert_eq!((read(r.path(), "new.txt"), mtime_s(r.path(), "new.txt")), (b"new".to_vec(), T0));
    assert_eq!(read(r.path(), "chg.txt"), b"v2");
    assert!(!r.path().join("old.txt").exists());
    assert_eq!(restore_files(r.path()), ["chg.txt", "old.txt"]);
    assert_eq!(std::fs::read(restored(r.path(), "chg.txt")).unwrap(), b"v1");
    assert!(tmp_files(r.path()).is_empty());
    assert_eq!(rep.counts(&plan), DoneCounts { copied: 1, replaced: 1, removed: 1, renamed: 0, skipped: 0 });
}
#[test] fn attributes_are_copied_and_read_only_targets_replaced() {
    let (l, r) = dirs();
    write_file(l.path(), "ro.txt", b"new", T0 + 100); set_attrs(l.path(), "ro.txt", true, true);
    write_file(r.path(), "ro.txt", b"old", T0);       set_attrs(r.path(), "ro.txt", true, false);
    sync_simple(l.path(), r.path(), Mode::Mirror);
    assert_eq!((read(r.path(), "ro.txt"), attrs(r.path(), "ro.txt")), (b"new".to_vec(), (true, true)));
    assert_eq!(std::fs::read(restored(r.path(), "ro.txt")).unwrap(), b"old");
}
#[test] fn source_changed_after_compare_is_skipped() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"v2", T0 + 100); write_file(r.path(), "a.txt", b"v1", T0);
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    write_file(l.path(), "a.txt", b"v3 changed", T0 + 500);
    let rep = exec(l.path(), r.path(), &plan, &RealFs, &ExecOptions::default(), &Control::default(), &NullSink);
    assert!(matches!(&rep.outcomes[0], OpOutcome::Skipped { kind: ProblemKind::SourceChanged, .. }));
    assert_eq!(read(r.path(), "a.txt"), b"v1");
}
#[test] fn source_changing_during_copy_is_skipped() {                 // Review Focus 3
    let (l, r) = dirs();
    write_file(l.path(), "rec.wav", b"part 1", T0 + 100); write_file(r.path(), "rec.wav", b"old", T0);
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    let fs = HookFs { inner: RealFs, after_copy: Box::new(|src| std::fs::write(src, b"part 1 + part 2").unwrap()) };
    let rep = exec(l.path(), r.path(), &plan, &fs, &ExecOptions::default(), &Control::default(), &NullSink);
    assert!(matches!(&rep.outcomes[0], OpOutcome::Skipped { kind: ProblemKind::SourceChanged, .. }));
    assert_eq!(read(r.path(), "rec.wav"), b"old");
    assert!(tmp_files(r.path()).is_empty());
}
#[cfg(windows)] #[test] fn locked_file_is_skipped_and_the_rest_continue() {
    let (l, r) = dirs();
    write_file(l.path(), "locked.txt", b"x", T0); write_file(l.path(), "free.txt", b"y", T0);
    let _lock = lock_file(&l.path().join("locked.txt"));
    let rep = sync_simple(l.path(), r.path(), Mode::Mirror);
    assert_eq!(rep.end, RunEnd::Completed);
    assert!(rep.outcomes.iter().any(|o| matches!(o, OpOutcome::Skipped { kind: ProblemKind::InUse, .. })));
    assert_eq!(read(r.path(), "free.txt"), b"y");
}
#[test] fn case_only_rename_is_a_rename() {
    let (l, r) = dirs();
    write_file(l.path(), "Photo.JPG", b"p", T0); write_file(r.path(), "photo.jpg", b"p", T0);
    sync_simple(l.path(), r.path(), Mode::Mirror);
    let names: Vec<_> = std::fs::read_dir(r.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["Photo.JPG"]);
}
#[test] fn unicode_names_and_long_paths_work() {
    let (l, r) = dirs();
    let long = format!("{}/na\u{ef}ve caf\u{e9} \u{65e5}\u{672c} \u{1f4f7}.jpg", vec!["d".repeat(60); 4].join("/"));
    write_file(l.path(), &long, b"u", T0); write_file(r.path(), &long, b"old", T0 - 100);
    sync_simple(l.path(), r.path(), Mode::Mirror);
    assert_eq!(read(r.path(), &long), b"u");
    assert_eq!(std::fs::read(restored(r.path(), &long)).unwrap(), b"old");
}
#[test] fn empty_folders_are_created_and_removed_but_not_with_leftovers() {
    let (l, r) = dirs();
    mkdir(l.path(), "keep/empty"); write_file(l.path(), "x.txt", b"x", T0);
    mkdir(r.path(), "gone/empty"); write_file(r.path(), "old/Thumbs.db", b"t", T0); write_file(r.path(), "old/a.txt", b"a", T0);
    let rep = sync_simple(l.path(), r.path(), Mode::Mirror);
    assert!(r.path().join("keep/empty").is_dir() && !r.path().join("gone").exists());
    assert!(restored(r.path(), "gone/empty").is_dir());
    assert!(r.path().join("old/Thumbs.db").exists());
    assert_eq!(restore_files(r.path()), ["old/a.txt"]);
    assert!(rep.outcomes.iter().any(|o| matches!(o, OpOutcome::Skipped { kind: ProblemKind::NotEmpty, .. })));
}
#[test] fn two_way_keeps_each_sides_old_versions_on_that_side() {
    let (l, r) = dirs();
    for d in [l.path(), r.path()] { write_file(d, "a.txt", b"v1", T0); write_file(d, "b.txt", b"v1", T0); }
    let st = state_from_scan(l.path(), r.path());
    write_file(l.path(), "a.txt", b"v2", T0 + 100);
    std::fs::remove_file(r.path().join("b.txt")).unwrap();
    let (_, plan) = plan_for(l.path(), r.path(), Mode::TwoWay, &Selection::default(), Some(&st));
    exec(l.path(), r.path(), &plan, &RealFs, &ExecOptions::default(), &Control::default(), &NullSink);
    assert_eq!(std::fs::read(restored(r.path(), "a.txt")).unwrap(), b"v1");
    assert_eq!(std::fs::read(restored(l.path(), "b.txt")).unwrap(), b"v1");
}
#[test] fn keep_both_leaves_both_versions_on_both_sides() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"left", T0 + 100); write_file(r.path(), "a.txt", b"right", T0 + 200);
    let mut sel = Selection::default(); sel.resolutions.insert(key("a.txt"), Resolution::KeepBoth);
    let (_, plan) = plan_for(l.path(), r.path(), Mode::TwoWay, &sel, None);
    exec(l.path(), r.path(), &plan, &RealFs, &ExecOptions::default(), &Control::default(), &NullSink);
    for d in [l.path(), r.path()] {
        assert_eq!((read(d, "a.txt"), read(d, "a (from HOMENAS).txt")), (b"left".to_vec(), b"right".to_vec()));
    }
}
#[test] fn target_appearing_after_compare_is_stashed_not_overwritten() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"new", T0);
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    write_file(r.path(), "a.txt", b"surprise", T0 + 999);
    exec(l.path(), r.path(), &plan, &RealFs, &ExecOptions::default(), &Control::default(), &NullSink);
    assert_eq!(read(r.path(), "a.txt"), b"new");
    assert_eq!(std::fs::read(restored(r.path(), "a.txt")).unwrap(), b"surprise");
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine --test exec`. Expected: FAIL.**
- [ ] **Step 3: Implement `exec.rs` with the sequential behaviour.**
- [ ] **Step 4: Run `cargo test -p filesync-engine --test exec`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: executor with safe copy, restore and verification`

---

### Task 11: Executor control: parallel copies, pause, cancel, lost connection, full disk

**Files:**
- Modify: `crates/engine/src/exec.rs`, `crates/engine/tests/support/fakes.rs`
- Test: `crates/engine/tests/control.rs`

**Interfaces:**
- Consumes: Task 10.
- Behaviour:
  - **Phases.** Renames, removes and folder creations run one at a time. Copies run on `opts.parallel_copies` scoped threads, which take ops from a shared index.
  - **Pause.** Takes effect before the next op starts and inside `on_bytes`, which blocks while paused. Emits `Paused` and `Resumed`.
  - **Cancel.** Copies in progress stop through `on_bytes` returning false, and their temporary files are removed. Ops not started become `NotRun`. The run ends `Cancelled`. This is how the spec's "removes any half-written temporary file" (5.5) is met.
  - **Lost connection.** Applies when an op fails with an error that is not `SourceChanged` or `DiskFull`.
    - Check `fs.reachable` for the target root, then the source root. If one is unreachable, emit `ConnectionLost { side }`.
    - Every `retry_every`, or at once on `retry_now()`, check again. Look at `cancel` every 100 ms.
    - When the root is back, emit `ConnectionBack { side }` and run the op again from step 1, with a new temporary name.
    - All workers wait while the connection is lost.
  - **Full disk.** `classify(e) == DiskFull` stops the run with `DiskFull { side: target }`. In-flight copies are cancelled and their temporary files removed. Ops not started become `NotRun`.
- Support `fakes.rs`:
  - `Fault { DiskFull, Drop, Io }`
  - `FaultyFs::new(fail_at: usize, fault: Fault) -> FaultyFs`, with `reconnect()` and `calls() -> usize`. It counts calls to every method except `reachable`.
    - `Drop`, at call `fail_at`: if the call is `copy_to_tmp`, write half the source to the temporary file first; then, from that call until `reconnect()`, every call fails with `NotConnected` and `reachable` returns false.
    - `DiskFull`: the first `copy_to_tmp` at or after `fail_at` writes half, then fails with `StorageFull`.
    - `Io`: call `fail_at` fails with `Other`.
  - `SlowFs::new(delay: Duration)`, with public fields `inner: RealFs`, `active: AtomicUsize` and `max_active: AtomicUsize`. Its `copy_to_tmp` sleeps for `delay` and records the peak concurrency.

- [ ] **Step 1: Write the failing tests**

```rust
fn twenty_files() -> (TempDir, TempDir) {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for i in 0..20 { write_file(l.path(), &format!("f{i:02}"), format!("content {i}").as_bytes(), T0); }
    (l, r)
}
fn opts(parallel: usize) -> ExecOptions { ExecOptions { parallel_copies: parallel, retry_every: Duration::from_millis(50) } }
#[test] fn copies_run_in_parallel_up_to_the_limit() {
    for (parallel, range) in [(1, 1..=1), (4, 2..=4)] {
        let (l, r) = twenty_files();
        let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
        let fs = SlowFs::new(Duration::from_millis(50));
        exec(l.path(), r.path(), &plan, &fs, &opts(parallel), &Control::default(), &NullSink);
        assert!(range.contains(&fs.max_active.load(Ordering::SeqCst)));
    }
}
#[test] fn cancel_stops_and_leaves_no_temporary_files() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    let ctrl = Arc::new(Control::default()); let c2 = ctrl.clone();
    let rec = Recorder::with_hook(move |e| if matches!(e, Event::OpFinished { .. }) { c2.cancel() });
    let rep = exec(l.path(), r.path(), &plan, &RealFs, &opts(1), &ctrl, &rec);
    assert_eq!(rep.end, RunEnd::Cancelled);
    assert_eq!(rep.outcomes[0], OpOutcome::Done);
    assert!(rep.outcomes[1..].iter().all(|o| *o == OpOutcome::NotRun));
    assert!(tmp_files(r.path()).is_empty());
}
#[test] fn pause_holds_until_resumed() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    let ctrl = Arc::new(Control::default()); let c2 = ctrl.clone();
    let rec = Arc::new(Recorder::with_hook(move |e| if matches!(e, Event::OpFinished { op: 0, .. }) { c2.pause() }));
    let (l2, r2, rec2, ctrl2) = (l.path().to_path_buf(), r.path().to_path_buf(), rec.clone(), ctrl.clone());
    let h = std::thread::spawn(move || exec(&l2, &r2, &plan, &RealFs, &opts(1), &ctrl2, &*rec2));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rec.count(|e| matches!(e, Event::OpFinished { .. })), 1);
    ctrl.resume();
    assert_eq!(h.join().unwrap().end, RunEnd::Completed);
}
#[test] fn lost_connection_waits_and_resumes() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    let fs = Arc::new(FaultyFs::new(12, Fault::Drop)); let fs2 = fs.clone();
    let rec = Recorder::with_hook(move |e| if matches!(e, Event::ConnectionLost { .. }) {
        let f = fs2.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(200)); f.reconnect() });
    });
    let rep = exec(l.path(), r.path(), &plan, &*fs, &opts(4), &Control::default(), &rec);
    assert_eq!(rep.end, RunEnd::Completed);
    for i in 0..20 { assert_eq!(read(r.path(), &format!("f{i:02}")), format!("content {i}").as_bytes()); }
    assert!(rec.position(|e| *e == Event::ConnectionLost { side: Side::Right }) < rec.position(|e| *e == Event::ConnectionBack { side: Side::Right }));
}
#[test] fn cancel_while_waiting_for_the_connection() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    let ctrl = Arc::new(Control::default()); let c2 = ctrl.clone();
    let rec = Recorder::with_hook(move |e| if matches!(e, Event::ConnectionLost { .. }) { c2.cancel() });
    let rep = exec(l.path(), r.path(), &plan, &FaultyFs::new(5, Fault::Drop), &opts(1), &ctrl, &rec);
    assert_eq!(rep.end, RunEnd::Cancelled);
}
#[test] fn full_disk_stops_the_run_cleanly() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    let rep = exec(l.path(), r.path(), &plan, &FaultyFs::new(0, Fault::DiskFull), &opts(1), &Control::default(), &NullSink);
    assert_eq!(rep.end, RunEnd::DiskFull { side: Side::Right });
    assert!(tmp_files(r.path()).is_empty());
    assert!(rep.outcomes.iter().skip(1).all(|o| *o == OpOutcome::NotRun));
}
#[test] fn byte_events_add_up_to_the_plan_total() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(l.path(), r.path(), Mode::Mirror, &Selection::default(), None);
    let rec = Recorder::default();
    exec(l.path(), r.path(), &plan, &RealFs, &opts(4), &Control::default(), &rec);
    let done: Vec<u64> = rec.events().iter().filter_map(|e| match e { Event::Bytes { done } => Some(*done), _ => None }).collect();
    assert!(done.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(*done.last().unwrap(), plan.bytes_total);
}
```

`Recorder` provides `with_hook`, `events() -> Vec<Event>`, `count(pred)` and `position(pred)`. `Event` derives `PartialEq` and `Clone`.

- [ ] **Step 2: Run `cargo test -p filesync-engine --test control`. Expected: FAIL.**
- [ ] **Step 3: Implement control in `exec.rs`.** Workers wait on a `Mutex` + `Condvar` gate that covers both "paused" and "connection lost".
- [ ] **Step 4: Run `cargo test -p filesync-engine --test control --test exec`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: parallel copies, pause, cancel, reconnect and full disk`

---

### Task 12: Windows platform: device identity, space, devices, keep-awake, probe

**Files:**
- Modify: `crates/engine/src/platform/mod.rs`, `crates/engine/src/platform/windows.rs`
- Test: `crates/engine/tests/platform.rs`, plus inline tests in `platform/mod.rs` for the pure functions

**Interfaces:**
- Produces:
  - `Location { Volume { serial: u32, rel: String }, Network { server: String, share: String, rel: String } }` (serde, `PartialEq`). `rel` is `/`-separated with no leading slash.
  - `Location::id(&self) -> String`:
    - `vol:XXXXXXXX/<rel key>`, with the serial as uppercase hex;
    - `net:<server>/<share>/<rel>`, all NFC lowercase.
  - `DeviceKind { Internal, External, Network }`, `DeviceInfo { kind: DeviceKind, name: String }`, `Space { free: u64, total: u64 }`, `Device { info: DeviceInfo, root: PathBuf, space: Option<Space> }`
  - `FolderRef { path: PathBuf, location: Location, device: DeviceInfo }`. `path` is the usable path; a mapped drive becomes its `\\server\share\...` form.
  - `trait Platform: Send + Sync`:
    - `resolve(&self, path: &Path) -> io::Result<FolderRef>`: fails with `NotFound` when the folder doesn't exist.
    - `locate(&self, loc: &Location) -> Option<PathBuf>`
    - `space(&self, path: &Path) -> io::Result<Space>`
    - `devices(&self) -> Vec<Device>`
    - `keep_awake(&self) -> io::Result<AwakeGuard>`
  - `AwakeGuard`, which releases the request on drop.
  - `current() -> Arc<dyn Platform>`
  - Pure functions:
    - `overlaps(a: &Location, b: &Location) -> bool`: true for the same volume, or the same server and share compared case-insensitively, when one `rel` key `is_within` the other.
    - `parse_unc(p: &Path) -> Option<(String, String, String)>`: accepts both `\\server\share\rest` and `\\?\UNC\server\share\rest`.
  - `Reachability { Reachable, Unreachable { detail: String }, TimedOut }`
  - `probe(path: &Path, timeout: Duration) -> Reachability`: `read_dir` on a helper thread.
  - `probe_with(check: impl FnOnce() -> io::Result<()> + Send + 'static, timeout: Duration) -> Reachability`
  - `WAKE_TIMEOUT = Duration::from_secs(60)`
- Windows APIs:
  - **Identity.** `GetVolumePathNameW` gives the volume root. `GetVolumeInformationW` gives the serial, the label and the file system. `GetDriveTypeW` gives the drive type. For a mapped `DRIVE_REMOTE` letter, `WNetGetConnectionW` gives the UNC path.
  - **External drives.** `DRIVE_REMOVABLE`, or `IOCTL_STORAGE_QUERY_PROPERTY` (`StorageDeviceProperty`) on `\\.\X:` opened with zero access, with `BusType == BusTypeUsb`.
  - **Space.** `GetDiskFreeSpaceExW`.
  - **Keep-awake.** `PowerCreateRequest` + `PowerSetRequest(PowerRequestSystemRequired)`; `PowerClearRequest` and `CloseHandle` on drop.
  - **`devices()`.** Every letter from `GetLogicalDrives`, skipping CD-ROM drives and drives with no root.
  - **`locate`.** Matches the volume serial across the drive letters and joins `rel`.
- Device names:
  - the drive holding `%SystemRoot%` → `"This PC"`;
  - any other drive → its volume label, or `"Local Disk (D:)"` when it has none;
  - a network share → the server name in uppercase.

- [ ] **Step 1: Write the failing tests**

```rust
// inline (pure)
fn net(server: &str, share: &str, rel: &str) -> Location { Location::Network { server: server.into(), share: share.into(), rel: rel.into() } }
#[test] fn location_ids_ignore_case() {
    assert_eq!(net("HOMENAS", "Photos", "2024").id(), net("homenas", "photos", "2024").id());
    assert_ne!(net("homenas", "photos", "2024").id(), net("homenas", "photos", "2025").id());
}
#[test] fn overlap_detects_same_or_nested_folders() {               // Review Focus 5
    assert!(overlaps(&net("HOMENAS", "photos", ""), &net("homenas", "Photos", "2024/jan")));
    assert!(overlaps(&net("nas", "s", "a"), &net("nas", "s", "a")));
    assert!(!overlaps(&net("nas", "s", "Photos"), &net("nas", "s", "Photos2")));
    assert!(!overlaps(&net("nas", "s", ""), &net("nas", "t", "")));
    let vol = |serial, rel: &str| Location::Volume { serial, rel: rel.into() };
    assert!(overlaps(&vol(7, "Users/x"), &vol(7, "users/X/Docs")));
    assert!(!overlaps(&vol(7, "a"), &vol(8, "a")));
}
#[test] fn parses_unc_paths() {
    assert_eq!(parse_unc(Path::new(r"\\HOMENAS\photos\2024\jan")), Some(("HOMENAS".into(), "photos".into(), "2024/jan".into())));
    assert_eq!(parse_unc(Path::new(r"\\?\UNC\nas\s\x")), Some(("nas".into(), "s".into(), "x".into())));
    assert_eq!(parse_unc(Path::new(r"C:\x")), None);
}
#[test] fn probe_times_out_while_a_nas_wakes() {
    let slow = probe_with(|| { std::thread::sleep(Duration::from_millis(300)); Ok(()) }, Duration::from_millis(50));
    assert_eq!(slow, Reachability::TimedOut);
}

// tests/platform.rs (Windows)
#[test] fn resolves_and_locates_a_local_folder() {
    let d = tempfile::tempdir_in(std::env::temp_dir()).unwrap();
    let p = platform::current();
    let fr = p.resolve(d.path()).unwrap();
    assert!(matches!(&fr.location, Location::Volume { serial, rel } if *serial != 0 && rel.ends_with(d.path().file_name().unwrap().to_str().unwrap())));
    assert_eq!((fr.device.kind, fr.device.name.as_str()), (DeviceKind::Internal, "This PC"));
    let back = p.locate(&fr.location).unwrap();
    assert!(back.to_string_lossy().eq_ignore_ascii_case(&std::path::absolute(d.path()).unwrap().to_string_lossy()));
}
#[test] fn space_and_devices() {
    let p = platform::current();
    let s = p.space(&std::env::temp_dir()).unwrap();
    assert!(s.free > 0 && s.total >= s.free);
    assert!(p.devices().iter().any(|d| d.info.name == "This PC"));
}
#[test] fn keep_awake_can_be_taken_and_released() { drop(platform::current().keep_awake().unwrap()); }
#[test] fn probe_reports_reachable_and_unreachable() {
    assert_eq!(probe(&std::env::temp_dir(), WAKE_TIMEOUT), Reachability::Reachable);
    assert!(matches!(probe(Path::new(r"C:\definitely\missing\folder"), WAKE_TIMEOUT), Reachability::Unreachable { .. }));
}
#[test] #[ignore = "manual: set FILESYNC_TEST_MAPPED to a mapped drive folder, e.g. Z:\\"]
fn mapped_drive_resolves_to_unc() {                                 // Review Focus 5
    let mapped = std::env::var("FILESYNC_TEST_MAPPED").unwrap();
    let fr = platform::current().resolve(Path::new(&mapped)).unwrap();
    assert!(matches!(fr.location, Location::Network { .. }));
    assert!(fr.path.to_string_lossy().starts_with(r"\\"));
    assert_eq!(fr.device.kind, DeviceKind::Network);
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine platform`. Expected: FAIL.**
- [ ] **Step 3: Implement the platform module.** Add the `windows` crate features each call needs: `Win32_System_Power`, `Win32_System_Threading`, `Win32_NetworkManagement_WNet`, `Win32_System_Ioctl`, `Win32_System_IO`, `Win32_Security`.
- [ ] **Step 4: Run `cargo test -p filesync-engine platform`. Expected: PASS** (the manual test is ignored).
- [ ] **Step 5: Commit**: `engine: Windows device identity, space, devices, keep-awake and probe`

---

### Task 13: Stored pair state

**Files:**
- Modify: `crates/engine/src/state.rs`, `crates/engine/src/testutil.rs`
- Test: inline tests

**Interfaces:**
- Consumes: `Comparison`, `Selection`, `Plan`, `RunReport`, `OpOutcome`.
- Produces:
  - `PairKey { id: String, swapped: bool }`, built with `PairKey::new(left_id: &str, right_id: &str)` (ids from `Location::id`).
    - `swapped = left_id > right_id`.
    - `id` = the first 32 hex characters of `blake3(min_id + "\n" + max_id)`.
  - `StateStore::new(data_dir: &Path)`, which stores files in `data_dir/pairs/<id>.state`.
    - `load(&self, key: &PairKey) -> Option<PairState>`: returns `None` when the file is missing or unreadable. When `swapped`, left and right metas are exchanged.
    - `save(&self, key: &PairKey, s: &PairState) -> io::Result<()>`: writes the 4 bytes `FSS1` followed by `postcard` bytes to a temporary file, then renames it over the old file.
  - `next_state(old: Option<&PairState>, cmp: &Comparison, sel: &Selection, plan: &Plan, report: &RunReport) -> PairState`. Rules:
    - Item that is the same on both sides (`Nothing`, no note, both present): record both metas.
    - Item whose ops all ended `Done`:
      - Copy or Replace: record both sides with the source meta.
      - RenameCase: record under the new spelling.
      - KeepBoth: record the original name with the left meta.
      - Remove: no entry.
    - Every other item keeps its old entry, if it had one. That covers items that are left out, blocked, conflicting, `NewerOnRight`, `DeletedOnRight` and not opted in, or whose op was `Skipped` or `NotRun`.
    - Old entries whose key isn't in `cmp` are dropped, unless the key lies within a left-out or blocked key.
- `testutil`: `report(plan, f: impl Fn(&Op) -> OpOutcome) -> RunReport` and `keys_of(&PairState) -> Vec<String>`.

- [ ] **Step 1: Write the failing tests**

```rust
fn labels() -> PlanOptions { PlanOptions { labels: PerSide::new("L".into(), "R".into()) } }
fn run(mode: Mode, l: Spec, r: Spec, old: Option<&PairState>, sel: &Selection, f: impl Fn(&Op) -> OpOutcome) -> PairState {
    let c = compare(mode, tree(l), tree(r), old);
    let p = build_plan(&c, sel, &labels());
    next_state(old, &c, sel, &p, &report(&p, f))
}
#[test] fn records_same_and_completed_items() {
    let st = state_of(&[("same",1,100)]);
    let next = run(Mode::TwoWay, &[("same",1,100), ("new",2,100)], &[("same",1,100)], Some(&st), &Selection::default(), |_| OpOutcome::Done);
    assert_eq!(keys_of(&next), ["new", "same"]);
    assert_eq!(next.entries[&key("new")].right, m(2,100));
}
#[test] fn completed_removals_drop_entries() {
    let st = state_of(&[("a",1,100), ("b",1,100)]);
    let next = run(Mode::TwoWay, &[("b",1,100)], &[("a",1,100), ("b",1,100)], Some(&st), &Selection::default(), |_| OpOutcome::Done);
    assert_eq!(keys_of(&next), ["b"]);
}
#[test] fn unfinished_ops_keep_the_old_entry() {
    let st = state_of(&[("a",1,100)]);
    for outcome in [OpOutcome::NotRun, OpOutcome::Skipped { kind: ProblemKind::InUse, detail: String::new() }] {
        let next = run(Mode::TwoWay, &[("a",2,200)], &[("a",1,100)], Some(&st), &Selection::default(), |_| outcome.clone());
        assert_eq!(next.entries[&key("a")].left, m(1,100));
    }
}
#[test] fn update_deletions_survive_a_failed_run() {                  // Review Focus 4
    let st = state_of(&[("a",1,100), ("b",1,100)]);
    let failed = |_: &Op| OpOutcome::Skipped { kind: ProblemKind::Other, detail: "x".into() };
    let next = run(Mode::Update, &[("a",1,100), ("b",2,200)], &[("b",1,100)], Some(&st), &Selection::default(), failed);
    let again = compare(Mode::Update, tree(&[("a",1,100), ("b",2,200)]), tree(&[("b",1,100)]), Some(&next));
    assert_eq!(act(&again, "a"), (Action::Nothing, Some(Note::DeletedOnRight)));
}
#[test] fn left_out_and_conflicting_keys_keep_old_entries() {
    let st = state_of(&[("d/x",1,100), ("c",1,100)]);
    let mut sel = Selection::default(); sel.left_out.insert(key("d"));
    let next = run(Mode::TwoWay, &[("c",2,200)], &[("c",3,300)], Some(&st), &sel, |_| OpOutcome::Done);
    assert_eq!(keys_of(&next), ["c", "d/x"]);
}
#[test] fn keys_gone_from_both_sides_are_dropped_and_first_update_records() {
    assert!(run(Mode::TwoWay, &[], &[], Some(&state_of(&[("a",1,100)])), &Selection::default(), |_| OpOutcome::Done).entries.is_empty());
    assert_eq!(keys_of(&run(Mode::Update, &[("a",1,100)], &[], None, &Selection::default(), |_| OpOutcome::Done)), ["a"]);
}
#[test] fn store_round_trips_swaps_and_survives_garbage() {
    let d = tempfile::tempdir().unwrap();
    let store = StateStore::new(d.path());
    let mut st = PairState::default();
    st.entries.insert(key("a"), StateEntry { path: RelPath::new("a"), kind: Kind::File, left: m(1,100), right: m(2,200) });
    store.save(&PairKey::new("vol:1/x", "vol:2/y"), &st).unwrap();
    assert_eq!(store.load(&PairKey::new("vol:1/x", "vol:2/y")).unwrap().entries[&key("a")].right, m(2,200));
    let swapped = store.load(&PairKey::new("vol:2/y", "vol:1/x")).unwrap();
    assert_eq!((swapped.entries[&key("a")].left, swapped.entries[&key("a")].right), (m(2,200), m(1,100)));
    let file = d.path().join("pairs").join(format!("{}.state", PairKey::new("vol:1/x", "vol:2/y").id));
    std::fs::write(&file, b"garbage").unwrap();
    assert!(store.load(&PairKey::new("vol:1/x", "vol:2/y")).is_none());
    assert!(store.load(&PairKey::new("vol:9/a", "vol:9/b")).is_none());
}
```

- [ ] **Step 2: Run `cargo test -p filesync-engine state`. Expected: FAIL.**
- [ ] **Step 3: Implement it.** Run `cargo add postcard --features use-std` and `cargo add blake3`. `PairState`, `StateEntry` and `Meta` need `Serialize`/`Deserialize`.
- [ ] **Step 4: Run `cargo test -p filesync-engine state`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: stored pair state for Update and Two-way`

---

### Task 14: Engine facade, run log and end-to-end tests

**Files:**
- Create: `crates/engine/src/engine.rs`, `crates/engine/src/log.rs`, `crates/engine/tests/support/invariants.rs`, `crates/engine/tests/support/fixtures.rs`
- Modify: `crates/engine/src/lib.rs`, which re-exports the public API
- Test: `crates/engine/tests/e2e.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `CompareRequest { left: PathBuf, right: PathBuf, mode: Mode, always_leave_out: Vec<String> }`
  - `ScanProgress { side: Side, entries: u64 }`
  - `Compared { mode: Mode, sides: PerSide<FolderRef>, comparison: Comparison, pair: PairKey, state: Option<PairState>, tmp_leftovers: PerSide<Vec<RelPath>> }`
  - `CompareError { Overlap, Unreachable { side: Side, detail: String }, Cancelled }`
  - `SyncError { Blocked(Vec<Guard>), NeedsConfirmation(Vec<Guard>) }` (`thiserror`)
  - `Engine::new(data_dir: PathBuf) -> Engine`: `platform::current()` + `RealFs`.
  - `Engine::with_parts(data_dir: PathBuf, platform: Arc<dyn Platform>, fs: Arc<dyn Fs>) -> Engine`
  - `Engine::platform(&self) -> &dyn Platform`
  - `Engine::compare(&self, req: &CompareRequest, progress: &(dyn Fn(ScanProgress) + Sync), cancel: &AtomicBool) -> Result<Compared, CompareError>`. Steps:
    1. Resolve both sides. A failure gives `Unreachable`.
    2. `overlaps` gives `Overlap`.
    3. Scan both sides at the same time on scoped threads.
    4. Take the `tmp_leftovers` out of both trees.
    5. Load the state for Update and Two-way only.
    6. Call `compare`.
  - `Engine::check(&self, c: &Compared, sel: &Selection) -> (Summary, Vec<Guard>)`. Free space comes from `platform.space`; if that fails, use `u64::MAX`.
  - `Engine::sync(&self, c: &Compared, sel: &Selection, confirmed: bool, opts: &ExecOptions, control: &Control, sink: &dyn EventSink) -> Result<RunReport, SyncError>`. Steps:
    1. Run `check`. Any blocking guard gives `Blocked`, which holds only the blocking guards. Otherwise, `LargeRemoval` without `confirmed` gives `NeedsConfirmation`.
    2. For each side this mode writes (Mirror and Update: right only; Two-way: both), run `purge_expired` and delete that side's `tmp_leftovers`.
    3. Take `keep_awake`.
    4. `build_plan`, using the device names as labels.
    5. `execute`.
    6. For Update and Two-way: `next_state`, then `StateStore::save`.
    7. `write_log` to `data_dir/logs/<run_folder_name(started)>.log` and set `report.log_path`.
  - `log::write_log(path: &Path, c: &Compared, plan: &Plan, report: &RunReport) -> io::Result<()>`:
    - header lines `From: <path>`, `To: <path>`, `Mode: <mode>`, `Started: <time>`;
    - one line per op: `<OpKind Display>\t<outcome>`, where the outcome is `done`, `skipped: <kind> (<detail>)` or `not run`;
    - a last line `Result: <end>`.
- Support:
  - `fixtures.rs`:
    - `all_differences(l, r)`: new, changed with the left newer, changed with the right newer, removed, same, case-renamed, an empty folder on each side, nested folders, a read-only destination file, a hidden source file and a Unicode name. Every file's content is unique.
    - `random(seed, l, r)`: uses `fastrand::Rng::with_seed`; creates up to 30 paths across 3 folders, each randomly only-left, only-right, same, left-newer or right-newer, with content `"{path}:{version}"`. It always adds a left-only `seed.txt`, so Mirror never meets the empty-source guard.
  - `invariants.rs`:
    - `Snapshot::take(root)`: key → (path, blake3 hash) for files, plus the set of folder keys. It skips `.filesync-restore` and temporary files.
    - `all_hashes(root)`: every file under the root, the restore folder included.
    - `assert_mirrored(l, r, left_out: &[&str])`: the same keys, and the same content for files.
    - `assert_no_data_lost(before: &Snapshot, root)`: every hash in `before` appears in `all_hashes(root)`.
  - `Env`:
    - `Env::new()` creates temp folders `data`, `left` and `right` and an `Engine::new(data)`.
    - `env.compare(mode) -> Compared`
    - `env.sync(&Compared, &Selection) -> RunReport` (confirmed, default options)
    - `env.assert_nothing_left_to_do(mode)`: after a fresh compare, totals new, changed and remove are all 0.
  - `act(&Comparison, &str) -> (Action, Option<Note>)`: the same helper as `testutil`'s, which integration tests can't see.
  - `SpacePlatform { inner: Arc<dyn Platform>, free: u64 }`: overrides `space` only.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn mirror_end_to_end() {
    let env = Env::new(); all_differences(env.left(), env.right());
    let (bl, br) = (Snapshot::take(env.left()), Snapshot::take(env.right()));
    let c = env.compare(Mode::Mirror); env.sync(&c, &Selection::default());
    assert_mirrored(env.left(), env.right(), &[]);
    assert_eq!(Snapshot::take(env.left()), bl);
    assert_no_data_lost(&br, env.right());
    env.assert_nothing_left_to_do(Mode::Mirror);
}
#[test] fn mirror_leaves_left_out_folders_untouched() {
    let env = Env::new();
    write_file(env.left(), "keep/a", b"a", T0); write_file(env.left(), "skip/b", b"b", T0); write_file(env.right(), "skip/old", b"o", T0);
    let c = env.compare(Mode::Mirror);
    let mut sel = Selection::default(); sel.left_out.insert(key("skip"));
    env.sync(&c, &sel);
    assert!(env.right().join("keep/a").exists() && env.right().join("skip/old").exists() && !env.right().join("skip/b").exists());
}
#[test] fn update_does_not_bring_back_deleted_files() {
    let env = Env::new(); write_file(env.left(), "a.txt", b"a", T0); write_file(env.left(), "b.txt", b"b", T0);
    let c = env.compare(Mode::Update); env.sync(&c, &Selection::default());
    std::fs::remove_file(env.right().join("b.txt")).unwrap();
    let c = env.compare(Mode::Update);
    let (s, _) = env.engine.check(&c, &Selection::default());
    assert_eq!((s.deleted_on_right, s.totals.new.files), (1, 0));
    env.sync(&c, &Selection::default());
    assert!(!env.right().join("b.txt").exists());
    let mut sel = Selection::default(); sel.opted_in.insert(key("b.txt"));
    env.sync(&env.compare(Mode::Update), &sel);
    assert_eq!(read(env.right(), "b.txt"), b"b");
}
#[test] fn update_without_stored_state_copies_everything_missing() {
    let env = Env::new(); write_file(env.left(), "b.txt", b"b", T0);
    env.sync(&env.compare(Mode::Update), &Selection::default());
    std::fs::remove_file(env.right().join("b.txt")).unwrap();
    std::fs::remove_dir_all(env.data().join("pairs")).unwrap();
    assert_eq!(act(&env.compare(Mode::Update).comparison, "b.txt").0, Action::Copy(Way::ToRight));
}
#[test] fn two_way_end_to_end() {
    let env = Env::new();
    write_file(env.left(), "a", b"a1", T0); write_file(env.right(), "b", b"b1", T0); write_file(env.left(), "c", b"c1", T0);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    write_file(env.left(), "a", b"a2", T0 + 100); write_file(env.right(), "b", b"b2", T0 + 100);
    std::fs::remove_file(env.right().join("c")).unwrap();
    let before = (Snapshot::take(env.left()), Snapshot::take(env.right()));
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    for d in [env.left(), env.right()] { assert_eq!((read(d, "a"), read(d, "b")), (b"a2".to_vec(), b"b2".to_vec())); assert!(!d.join("c").exists()); }
    assert_no_data_lost(&before.0, env.left()); assert_no_data_lost(&before.1, env.right());
    env.assert_nothing_left_to_do(Mode::TwoWay);
}
#[test] fn two_way_conflicts_are_left_alone_until_resolved() {
    let env = Env::new(); write_file(env.left(), "a", b"left", T0); write_file(env.right(), "a", b"right", T0 + 100);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    assert_eq!((read(env.left(), "a"), read(env.right(), "a")), (b"left".to_vec(), b"right".to_vec()));
    let mut sel = Selection::default(); sel.resolutions.insert(key("a"), Resolution::KeepRight);
    env.sync(&env.compare(Mode::TwoWay), &sel);
    assert_eq!(read(env.left(), "a"), b"right");
    assert_eq!(std::fs::read(restored(env.left(), "a")).unwrap(), b"left");
}
#[test] fn swapping_sides_reuses_two_way_state() {
    let env = Env::new(); write_file(env.left(), "a", b"a", T0);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    std::fs::remove_file(env.left().join("a")).unwrap();
    let c = env.compare_swapped(Mode::TwoWay);                   // left = env.right(), right = env.left()
    assert_eq!(act(&c.comparison, "a").0, Action::Remove(Side::Left));
}
#[test] fn random_scenarios_keep_every_invariant() {
    for seed in 0..30 { for mode in [Mode::Mirror, Mode::Update, Mode::TwoWay] {
        let env = Env::new(); random(seed, env.left(), env.right());
        let (bl, br) = (Snapshot::take(env.left()), Snapshot::take(env.right()));
        env.sync(&env.compare(mode), &Selection::default());
        if mode != Mode::TwoWay { assert_eq!(Snapshot::take(env.left()), bl, "seed {seed} {mode:?}"); } else { assert_no_data_lost(&bl, env.left()); }
        assert_no_data_lost(&br, env.right());
        if mode == Mode::Mirror { assert_mirrored(env.left(), env.right(), &[]); }
        env.assert_nothing_left_to_do(mode);
    }}
}
#[test] fn overlapping_or_unreachable_folders_are_refused() {
    let env = Env::new(); mkdir(env.left(), "inner");
    let req = |l: &Path, r: &Path| CompareRequest { left: l.into(), right: r.into(), mode: Mode::Mirror, always_leave_out: vec![] };
    let cmp = |r: CompareRequest| env.engine.compare(&r, &|_| {}, &AtomicBool::new(false));
    assert!(matches!(cmp(req(env.left(), env.left())), Err(CompareError::Overlap)));
    assert!(matches!(cmp(req(env.left(), &env.left().join("inner"))), Err(CompareError::Overlap)));
    assert!(matches!(cmp(req(env.left(), &env.right().join("missing"))), Err(CompareError::Unreachable { side: Side::Right, .. })));
}
#[test] fn guard_rails_stop_sync() {
    let env = Env::new(); write_file(env.right(), "a", b"a", T0);
    let run = |c: &Compared, confirmed| env.engine.sync(c, &Selection::default(), confirmed, &ExecOptions::default(), &Control::default(), &NullSink);
    assert!(matches!(run(&env.compare(Mode::Mirror), true), Err(SyncError::Blocked(g)) if g == [Guard::EmptySourceMirror]));
    write_file(env.left(), "k", b"k", T0);
    assert!(matches!(run(&env.compare(Mode::Mirror), false), Err(SyncError::NeedsConfirmation(_))));
    assert!(run(&env.compare(Mode::Mirror), true).is_ok());
    let tight = Env::with_platform(Arc::new(SpacePlatform { inner: platform::current(), free: 0 }));
    write_file(tight.left(), "big", b"12345", T0);
    assert!(matches!(tight.engine.sync(&tight.compare(Mode::Mirror), &Selection::default(), true, &ExecOptions::default(), &Control::default(), &NullSink),
        Err(SyncError::Blocked(g)) if matches!(g[..], [Guard::NotEnoughSpace { side: Side::Right, need: 5, free: 0 }])));
}
#[test] fn only_written_sides_are_cleaned() {
    let env = Env::new();
    for d in [env.left(), env.right()] {
        write_file(d, ".filesync-restore/2020-01-01 00-00-00/x", b"x", T0);
        write_file(d, ".~fs00000000.filesync-tmp", b"partial", T0);
    }
    write_file(env.left(), "f", b"f", T0);
    env.sync(&env.compare(Mode::Mirror), &Selection::default());
    assert!(env.left().join(".filesync-restore/2020-01-01 00-00-00/x").exists() && env.left().join(".~fs00000000.filesync-tmp").exists());
    assert!(!env.right().join(".filesync-restore/2020-01-01 00-00-00").exists() && !env.right().join(".~fs00000000.filesync-tmp").exists());
}
#[test] fn log_lists_every_operation() {
    let env = Env::new(); write_file(env.left(), "new.txt", b"n", T0);
    let rep = env.sync(&env.compare(Mode::Mirror), &Selection::default());
    let log = std::fs::read_to_string(rep.log_path.unwrap()).unwrap();
    assert!(log.contains("Mode: Mirror") && log.contains("copy L->R new.txt\tdone") && log.trim_end().ends_with("Result: Completed"));
}
```

`Env` also provides `left()`, `right()`, `data()`, `compare_swapped(mode)` and `with_platform(Arc<dyn Platform>)`. `Snapshot` derives `PartialEq` and `Debug`.

- [ ] **Step 2: Run `cargo test -p filesync-engine --test e2e`. Expected: FAIL.**
- [ ] **Step 3: Implement `engine.rs`, `log.rs` and the support code.**
- [ ] **Step 4: Run `cargo test -p filesync-engine`. Expected: every test PASSES.**
- [ ] **Step 5: Commit**: `engine: Engine facade, run log and end-to-end invariants`

---

### Task 15: Fault injection at every operation

**Files:**
- Test: `crates/engine/tests/faults.rs`, using `FaultyFs` (Task 11), `Env`, the invariants and the fixtures (Task 14).

**Interfaces:**
- Consumes: `Engine::with_parts`, `FaultyFs`, `Fault`, `Snapshot`, `all_hashes`, `assert_no_data_lost`, `assert_mirrored`.
- Helper `check_every_fault_point(mode, setup: fn(&Env))`:
  1. Run `setup` on a fresh `Env`, then run the sync with `FaultyFs::new(usize::MAX, Fault::Io)` to count the calls, `n`.
  2. For every `k` in `0..n` and every `fault` in `[Fault::DiskFull, Fault::Drop, Fault::Io]`:
     1. Start from a fresh `Env` and run `setup`. Record `known` = `all_hashes` of both sides, and the `Snapshot`s.
     2. Compare, then sync through an engine built on `Arc::new(FaultyFs::new(k, fault))`. The sink cancels on `ConnectionLost`, as if the user gave up.
     3. Every file outside the restore folder whose name isn't a temporary name must have a hash in `known`. This proves no half-written file sits under a real name.
     4. Compare and sync again with `RealFs`.
     5. The mode's invariants must hold: `assert_mirrored` for Mirror; `assert_nothing_left_to_do` for every mode. No data is lost relative to the first snapshots, and no `*.filesync-tmp` file remains on any written side.
- Setups:
  - Mirror and Update use `all_differences`.
  - Two-way first syncs a base and then changes both sides without conflicts: edit `a` on the left, edit `b` on the right, delete `c` on the right, add `d` on the left.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn every_fault_point_is_safe_in_mirror() { check_every_fault_point(Mode::Mirror, |e| all_differences(e.left(), e.right())); }
#[test] fn every_fault_point_is_safe_in_update() { check_every_fault_point(Mode::Update, |e| all_differences(e.left(), e.right())); }
#[test] fn every_fault_point_is_safe_in_two_way() { check_every_fault_point(Mode::TwoWay, two_way_changes); }
```

- [ ] **Step 2: Run `cargo test -p filesync-engine --test faults`.** Expected: the tests compile and either PASS or expose real executor bugs. Every failure is a bug to fix in `exec.rs` or `engine.rs`. Never weaken the checks.
- [ ] **Step 3: Fix any defects found.** For each fix, add a targeted test in `tests/exec.rs` or `tests/control.rs` that reproduces it.
- [ ] **Step 4: Run `cargo test -p filesync-engine`. Expected: PASS.**
- [ ] **Step 5: Commit**: `engine: fault injection at every operation`

---

### Task 16: Command-line tool

**Files:**
- Create: `crates/cli/Cargo.toml` (`[[bin]] name = "filesync"`), `crates/cli/src/main.rs`
- Test: `crates/cli/tests/cli.rs`

**Interfaces:**
- Consumes: the `Engine` facade and `fmt` helpers.
- Commands, with `clap` derive:
  - `filesync compare <FROM> <TO> [--mode mirror|update|two-way] [--leave-out <REL>]... [--always-leave-out <NAME>]...`
  - `filesync sync <FROM> <TO> [same options] [--copy-deleted <REL>]... [--resolve <REL>=keep-left|keep-right|keep-both]... [--yes]`
  - `--mode` defaults to `mirror`.
- Data folder: `FILESYNC_DATA_DIR`, otherwise `%LOCALAPPDATA%\FileSync`.
- `fmt_bytes(u64) -> String`, using 1000-based units with one decimal for KB and up: `3 B`, `1.5 MB`, `18.3 GB`.
- Output of `compare`:
  ```
  From: <device name>  <path>
  To: <device name>  <path>
  Mode: Mirror | Update | Two-way
  New: <files> (<size>)
  Changed: <files> (<size>)
  Remove: <files> (<size>)
  Same: <files>
  Conflicts: <n>                        (Two-way only)
  Warning: <n> files will be removed from <To device>: <first few>[ and <rest> more]
  Warning: <n> files on <To device> are newer and will be replaced: <first few>
  Warning: <n> conflicts will be left alone: <first few>
  Info: <n> files deleted on <To device> since last time won't be copied again.
  Skipped: <path> (<reason>)
  Blocked: <guard in plain words>
  ```
- Behaviour of `sync`:
  1. Prints the same summary.
  2. On `NeedsConfirmation` without `--yes`: prompts `Type yes to remove <n> files from <device>: `.
  3. Ctrl+C cancels through `Control::cancel` (crate `ctrlc`).
  4. Progress is one `\r`-updated line: `<done> of <total>  <file>`.
  5. Prints `Lost connection to <device>. Waiting for it to come back…` on `ConnectionLost`.
  6. Ends with `Done. <copied> copied, <replaced> replaced, <removed> removed (restorable for 30 days).`, then one line `Skipped: <path>: <kind>` per problem, then `Log: <path>`.
- Exit codes:
  - `0`: OK
  - `1`: error, unreachable or overlap
  - `2`: blocked by a guard
  - `3`: cancelled, or ended on a full disk

- [ ] **Step 1: Write the failing tests**

```rust
fn bin() -> Command { let mut c = Command::new(env!("CARGO_BIN_EXE_filesync")); c.env("FILESYNC_DATA_DIR", tempfile::tempdir().unwrap().keep()); c }
#[test] fn compare_prints_totals() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(l.path().join("a.txt"), b"abc").unwrap();
    let out = bin().args(["compare"]).arg(l.path()).arg(r.path()).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success() && text.contains("Mode: Mirror") && text.contains("New: 1 (3 B)") && text.contains("Remove: 0"));
}
#[test] fn sync_mirrors_and_reports() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(l.path().join("a.txt"), b"abc").unwrap();
    let out = bin().args(["sync", "--yes"]).arg(l.path()).arg(r.path()).output().unwrap();
    assert!(out.status.success() && String::from_utf8(out.stdout).unwrap().contains("Done. 1 copied"));
    assert_eq!(std::fs::read(r.path().join("a.txt")).unwrap(), b"abc");
}
#[test] fn empty_source_mirror_is_blocked_with_exit_code_2() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(r.path().join("a.txt"), b"abc").unwrap();
    let out = bin().args(["sync", "--yes"]).arg(l.path()).arg(r.path()).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stdout).unwrap().contains("Blocked:"));
    assert!(r.path().join("a.txt").exists());
}
#[test] fn sizes_are_formatted_like_the_mockups() {
    assert_eq!([fmt_bytes(3), fmt_bytes(1_500_000), fmt_bytes(18_300_000_000)], ["3 B", "1.5 MB", "18.3 GB"]);
}
```

`fmt_bytes` lives in `crates/cli/src/fmt.rs` and is exposed through a `lib.rs` (`filesync_cli::fmt_bytes`) so the test can import it.

- [ ] **Step 2: Run `cargo test -p filesync-cli`. Expected: FAIL.**
- [ ] **Step 3: Implement the CLI.** Run `cargo add clap --features derive` and `cargo add ctrlc`.
- [ ] **Step 4: Run `cargo test --workspace`. Expected: PASS.**
- [ ] **Step 5: Commit**: `cli: filesync compare and sync`

---

### Task 17: Performance check and manual pass on real devices

**Files:**
- Create: `crates/engine/tests/perf.rs`, `crates/engine/tests/perf_memory.rs`, `docs/superpowers/notes/2026-12-manual-pass.md`

**Interfaces:**
- Consumes: `scan`, `compare`, `summarize`, the CLI.

- [ ] **Step 1: Write the performance tests** (`#[ignore]`, run in release mode).

```rust
// perf.rs
#[test] #[ignore] fn scan_100k_files_takes_seconds() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..100_000 { write_file(d.path(), &format!("d{}/f{i}", i / 1000), b"x", T0); }
    let t = std::time::Instant::now();
    assert_eq!(scan_ok(d.path()).file_count(), 100_000);
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
}
// perf_memory.rs: a counting #[global_allocator] that tracks current and peak bytes
#[test] #[ignore] fn compare_a_million_files_stays_under_1_gib() {
    let mk = |v: i64| (0..1_000_000).map(|i| (format!("d{}/f{i}.jpg", i / 1000), 1_000u64, v)).collect::<Vec<_>>();
    let c = compare(Mode::Mirror, tree_from(&mk(100)), tree_from(&mk(200)), None);
    let _ = summarize(&c, &Selection::default());
    assert!(PEAK.load(Ordering::SeqCst) < 1 << 30, "peak {} bytes", PEAK.load(Ordering::SeqCst));
}
```

`tree_from` builds a `Tree` directly from its public fields. `testutil` is `#[cfg(test)]` and not visible from integration tests, so the builder is repeated here.

- [ ] **Step 2: Run `cargo test -p filesync-engine --release --test perf --test perf_memory -- --ignored --nocapture`. Expected: PASS, with the times and the peak printed.** If a test fails, profile and fix it: scanning in parallel per top-level folder, or a smaller `Item`. Keep the thresholds.
- [ ] **Step 3: Manual pass with the owner.** Ask the owner for:
  - their external SSD's model and file system (exFAT preferred, to cover 2-second times);
  - their NAS's model and share path.

  Record them in `docs/superpowers/notes/2026-12-manual-pass.md`. Use a new `FileSync-test` folder on the PC, the SSD and the NAS, with about 2 GB of copied sample files. Never use the owner's real folders. Build with `cargo build --release -p filesync-cli` and run each check, recording pass or fail in the notes:

  | # | Check | Expected |
  |---|---|---|
  | 1 | Mirror PC → SSD, then `compare` again | Second compare: New 0, Changed 0, Remove 0, even on exFAT |
  | 2 | Edit and delete files on the PC, Mirror again | Old versions under `E:\FileSync-test\.filesync-restore\<run>\`, with the folder hidden |
  | 3 | Unplug the SSD during a large Mirror, then plug it back in | "Lost connection to …" appears, the sync continues by itself and the result is correct; no `.filesync-tmp` files remain after the next sync |
  | 4 | Mirror PC → NAS by `\\server\share` and by the mapped letter; run `FILESYNC_TEST_MAPPED=Z:\FileSync-test cargo test -p filesync-engine --test platform -- --ignored` | Both work; the mapped test passes; comparing the mapped and UNC forms of one folder is refused as overlapping |
  | 5 | Leave the NAS until its disks sleep, then `compare` | Waits and succeeds within about 60 s |
  | 6 | Unplug the network cable during a sync to the NAS, then reconnect | Pauses, then continues to a correct result |
  | 7 | Update PC → NAS, delete a file on the NAS, Update again | Not copied back; "Info: 1 files deleted on … won't be copied again"; `--copy-deleted` brings it back |
  | 8 | Two-way PC ↔ NAS: edit different files on each side, then the same file on both | The edits cross over; the shared file is reported as a conflict and left alone; `--resolve …=keep-both` gives `name (from <device>).ext` on both sides |
  | 9 | Copy one 5 GB file to the NAS over wired gigabit | At least 90 MB/s (bytes ÷ seconds shown by the CLI) |
  | 10 | A folder with a path over 260 characters and emoji names | Copied, then removed into the restore folder, without errors |

- [ ] **Step 4: Fix any failures.** Each fix gets a regression test in the relevant task's test file. Rerun the failed checks and update the notes.
- [ ] **Step 5: Commit**: `engine: performance checks and manual pass notes`

---

## Self-review (done while writing)

- **Spec coverage:**
  - §6.1 modes → Tasks 4 and 8
  - §6.2 restore → Tasks 9 and 14
  - §6.3 guard rails → Tasks 7 and 14
  - §6.4 safe copying → Tasks 9 and 10
  - §6.5 interruptions → Tasks 11 and 15
  - §6.6 Two-way → Tasks 5 and 13
  - §6.7 excludes → Task 2
  - §6.8 identity → Task 12
  - §7 performance → Tasks 11 and 17
  - §8.2 testing → Tasks 14, 15 and 17
  - §5.3 and §5.4 data (totals, warnings, information line, folder rows, file list) → Task 6
  - §5.1 reachability and NAS waking → Task 12 `probe`
  - §5.5 progress, pause, cancel, keep-awake and lost connection → Tasks 11, 12 and 14
  - §5.6 result counts, problems, log and restore folder → Tasks 10 and 14
  - Moved to plan 2: the window and the views, Recent, settings storage, drive plug and unplug events, taskbar progress, notifications, Mica and the installer.
- **Interpretation:** Cancel stops copies in progress at once and deletes their temporary files, rather than finishing a possibly huge file first. This meets 5.5's "removes any half-written temporary file", and the old version always stays in place.

---

## Execution Handoff

See the message that accompanies this plan.
