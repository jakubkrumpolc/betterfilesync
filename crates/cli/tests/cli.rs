//! Runs the built `filesync` binary on real temporary folders.

use filesync_cli::fmt_bytes;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_filesync"));
    c.env("FILESYNC_DATA_DIR", tempfile::tempdir().unwrap().keep());
    c
}

fn bin_in(data: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_filesync"));
    c.env("FILESYNC_DATA_DIR", data);
    c
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

/// The last line of `text`, after any progress line that `\r` overwrote.
fn last_line(text: &str) -> &str {
    text.trim_end().rsplit(['\r', '\n']).next().unwrap_or("")
}

/// Runs `cmd` with `input` on its standard input.
fn run_with_input(mut cmd: Command, input: &str) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn compare_prints_totals() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(l.path().join("a.txt"), b"abc").unwrap();
    let out = bin()
        .args(["compare"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.status.success()
            && text.contains("Mode: Mirror")
            && text.contains("New: 1 (3 B)")
            && text.contains("Remove: 0")
    );
}

#[test]
fn sync_mirrors_and_reports() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(l.path().join("a.txt"), b"abc").unwrap();
    let out = bin()
        .args(["sync", "--yes"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert!(
        out.status.success()
            && String::from_utf8(out.stdout)
                .unwrap()
                .contains("Done. 1 copied")
    );
    assert_eq!(std::fs::read(r.path().join("a.txt")).unwrap(), b"abc");
}

#[test]
fn sync_shows_the_copy_speed_only_when_bytes_were_copied() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(l.path().join("a.txt"), b"abc").unwrap();
    let run = || {
        let out = bin()
            .args(["sync", "--yes"])
            .arg(l.path())
            .arg(r.path())
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    let first = run();
    let lines: Vec<&str> = first.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("Copied 3 B in "))
        .unwrap_or_else(|| panic!("no Copied line in:\n{first}"));
    assert!(lines[at].ends_with("/s)."), "{}", lines[at]);
    assert!(lines[at - 1].starts_with("Done. 1 copied"), "{first}");

    let second = run();
    assert!(!second.contains("Copied "), "{second}");
}

#[test]
fn the_done_line_counts_removed_files_only() {
    // M1: "1 file … will be removed" is followed by "1 removed", not by the
    // three folders around it as well.
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("keep.txt"), b"k").unwrap();
    fs::create_dir_all(r.path().join("old/a/b")).unwrap();
    fs::write(r.path().join("old/a/b/x.txt"), b"x").unwrap();
    for name in ["keep.txt", "1.txt", "2.txt", "3.txt"] {
        fs::write(r.path().join(name), b"k").unwrap();
    }
    fs::write(l.path().join("1.txt"), b"k").unwrap();
    fs::write(l.path().join("2.txt"), b"k").unwrap();
    fs::write(l.path().join("3.txt"), b"k").unwrap();
    let out = bin()
        .args(["sync", "--yes"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("Warning: 1 file and 3 empty folders will be removed from"),
        "{text}"
    );
    assert!(
        text.contains("Done. 0 copied, 0 replaced, 1 removed"),
        "{text}"
    );
    assert!(!r.path().join("old").exists());
}

#[test]
fn compare_mentions_folder_only_changes() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("keep.txt"), b"k").unwrap();
    fs::copy(l.path().join("keep.txt"), r.path().join("keep.txt")).unwrap();
    fs::create_dir(l.path().join("new")).unwrap();
    fs::create_dir_all(r.path().join("old/in")).unwrap();
    let out = bin()
        .arg("compare")
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    let text = stdout(&out);
    assert!(text.contains("Folders: 1 to add, 2 to remove"), "{text}");
    assert!(
        text.contains("Warning: 2 empty folders will be removed from"),
        "{text}"
    );
    assert!(text.contains(": old, old/in"), "{text}");
}

#[test]
fn a_record_that_cannot_be_saved_is_a_warning() {
    // M2: a data folder whose `pairs` is a file.
    let data = tempfile::tempdir().unwrap();
    fs::write(data.path().join("pairs"), b"in the way").unwrap();
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("a.txt"), b"a").unwrap();
    let out = bin_in(data.path())
        .args(["sync", "--yes", "--mode", "update"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let text = stdout(&out);
    let lines: Vec<&str> = text.lines().collect();
    let at = |prefix: &str| {
        lines
            .iter()
            .position(|l| l.starts_with(prefix))
            .unwrap_or_else(|| panic!("no {prefix:?} line in:\n{text}"))
    };
    let warning = at("Warning: couldn't save this sync's record: ");
    assert!(warning > at("Done. 1 copied"), "{text}");
    assert!(
        lines[warning].ends_with(". The next compare may show changes that were already synced."),
        "{}",
        lines[warning]
    );
    assert_eq!(fs::read(r.path().join("a.txt")).unwrap(), b"a");

    // A record that was saved gives no warning.
    fs::remove_file(data.path().join("pairs")).unwrap();
    let out = bin_in(data.path())
        .args(["sync", "--yes", "--mode", "update"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert!(!stdout(&out).contains("couldn't save"), "{}", stdout(&out));
}

#[test]
fn empty_source_mirror_is_blocked_with_exit_code_2() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(r.path().join("a.txt"), b"abc").unwrap();
    let out = bin()
        .args(["sync", "--yes"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stdout).unwrap().contains("Blocked:"));
    assert!(r.path().join("a.txt").exists());
}

#[test]
fn sizes_are_formatted_like_the_mockups() {
    assert_eq!(
        [
            fmt_bytes(3),
            fmt_bytes(1_500_000),
            fmt_bytes(18_300_000_000)
        ],
        ["3 B", "1.5 MB", "18.3 GB"]
    );
}

#[test]
fn sizes_at_unit_edges() {
    assert_eq!(fmt_bytes(0), "0 B");
    assert_eq!(fmt_bytes(999), "999 B");
    assert_eq!(fmt_bytes(1_000), "1.0 KB");
    assert_eq!(fmt_bytes(999_950), "1.0 MB");
    assert_eq!(fmt_bytes(999_949), "999.9 KB");
}

#[test]
fn leave_out_keeps_a_folder_out_of_the_sync() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::create_dir_all(l.path().join("keep")).unwrap();
    fs::create_dir_all(l.path().join("skip")).unwrap();
    fs::write(l.path().join("keep/a.txt"), b"a").unwrap();
    fs::write(l.path().join("skip/b.txt"), b"b").unwrap();
    let out = bin()
        .args(["sync", "--yes", "--leave-out", "skip"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(r.path().join("keep/a.txt").exists());
    assert!(!r.path().join("skip/b.txt").exists());
}

#[test]
fn unknown_rel_exits_1_and_writes_nothing() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("a.txt"), b"a").unwrap();
    let out = bin()
        .args(["sync", "--yes", "--leave-out", "nope"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("Not in the compare: nope"));
    assert!(!r.path().join("a.txt").exists());
}

#[test]
fn overlap_exits_1() {
    let l = tempfile::tempdir().unwrap();
    let inner = l.path().join("inner");
    fs::create_dir(&inner).unwrap();
    fs::write(l.path().join("a.txt"), b"a").unwrap();
    let out = bin()
        .args(["sync", "--yes"])
        .arg(l.path())
        .arg(&inner)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("The folders overlap: one is inside the other."));
    assert!(!inner.join("a.txt").exists());
}

#[test]
fn update_deleted_on_right_is_reported_and_can_be_copied_back() {
    let data = tempfile::tempdir().unwrap();
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("a.txt"), b"abc").unwrap();
    fs::write(l.path().join("b.txt"), b"def").unwrap();
    let update = |verb: &str, extra: &[&str]| {
        let mut c = bin_in(data.path());
        c.args([verb, "--mode", "update"]).args(extra);
        c.arg(l.path()).arg(r.path());
        c.output().unwrap()
    };
    assert!(update("sync", &["--yes"]).status.success());
    fs::remove_file(r.path().join("a.txt")).unwrap();

    let out = update("compare", &[]);
    assert!(
        stdout(&out).contains("Info: 1 file deleted on"),
        "{}",
        stdout(&out)
    );

    assert!(update("sync", &["--yes"]).status.success());
    assert!(!r.path().join("a.txt").exists());

    assert!(
        update("sync", &["--yes", "--copy-deleted", "a.txt"])
            .status
            .success()
    );
    assert_eq!(fs::read(r.path().join("a.txt")).unwrap(), b"abc");
}

#[test]
fn large_removal_needs_typed_yes() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("a.txt"), b"a").unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        fs::write(r.path().join(name), b"a").unwrap();
    }
    let run = |input: &str| {
        let mut c = bin();
        c.arg("sync").arg(l.path()).arg(r.path());
        run_with_input(c, input)
    };

    let out = run("no\n");
    assert_eq!(out.status.code(), Some(3));
    assert!(stdout(&out).contains("Type yes to remove 3 files from"));
    assert!(stdout(&out).contains("Cancelled. Nothing was changed."));
    assert!(r.path().join("b.txt").exists());

    let out = run("yes\n");
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(stdout(&out).contains("3 removed"));
    assert!(!r.path().join("b.txt").exists());
}

#[test]
fn a_folder_gone_after_the_compare_exits_1_and_writes_nothing() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("a.txt"), b"a").unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        fs::write(r.path().join(name), b"old").unwrap();
    }
    // The sync waits at the removal prompt. Meanwhile the To folder goes.
    let mut child = bin()
        .arg("sync")
        .arg(l.path())
        .arg(r.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = child.stdout.take().unwrap();
    let mut seen = Vec::new();
    let mut buf = [0u8; 256];
    while !String::from_utf8_lossy(&seen).contains("Type yes to remove") {
        let n = out.read(&mut buf).unwrap();
        assert!(n > 0, "no prompt in:\n{}", String::from_utf8_lossy(&seen));
        seen.extend_from_slice(&buf[..n]);
    }
    let moved = r.path().with_extension("moved");
    fs::rename(r.path(), &moved).unwrap();
    child.stdin.take().unwrap().write_all(b"yes\n").unwrap();
    out.read_to_end(&mut seen).unwrap();
    let done = child.wait_with_output().unwrap();
    fs::rename(&moved, r.path()).unwrap();
    assert_eq!(done.status.code(), Some(1));
    assert!(
        stderr(&done).contains("The To folder can't be found. Reconnect it and compare again."),
        "{}",
        stderr(&done)
    );
    assert!(!String::from_utf8_lossy(&seen).contains("Done."));
    let mut names: Vec<_> = fs::read_dir(r.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["a.txt", "b.txt", "c.txt", "d.txt"]);
    assert_eq!(fs::read(r.path().join("a.txt")).unwrap(), b"old");
}

#[test]
fn folder_changed_names_the_side() {
    use filesync_cli::output::folder_changed_text;
    use filesync_engine::Side;
    assert_eq!(
        folder_changed_text(Side::Left),
        "The From folder is now on a different drive. Compare again."
    );
    assert_eq!(
        folder_changed_text(Side::Right),
        "The To folder is now on a different drive. Compare again."
    );
}

#[test]
fn folder_gone_names_the_side() {
    use filesync_cli::output::folder_gone_text;
    use filesync_engine::Side;
    assert_eq!(
        folder_gone_text(Side::Left),
        "The From folder can't be found. Reconnect it and compare again."
    );
    assert_eq!(
        folder_gone_text(Side::Right),
        "The To folder can't be found. Reconnect it and compare again."
    );
}

#[test]
fn two_way_conflict_follows_resolve() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("a.txt"), b"left version").unwrap();
    fs::write(r.path().join("a.txt"), b"right").unwrap();
    let compare = bin()
        .args(["compare", "--mode", "two-way"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert!(
        stdout(&compare).contains("Conflicts: 1"),
        "{}",
        stdout(&compare)
    );

    let out = bin()
        .args([
            "sync",
            "--yes",
            "--mode",
            "two-way",
            "--resolve",
            "a.txt=keep-left",
        ])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(fs::read(r.path().join("a.txt")).unwrap(), b"left version");
}

#[test]
fn resolve_on_an_item_that_is_no_conflict_exits_1_and_writes_nothing() {
    // M10b: a flag the sync would ignore is an error, like a typo.
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for d in [l.path(), r.path()] {
        fs::write(d.join("same.txt"), b"same").unwrap();
    }
    fs::write(l.path().join("new.txt"), b"new").unwrap();
    fs::write(l.path().join("k"), b"file").unwrap();
    fs::create_dir(r.path().join("k")).unwrap();
    let sync = |mode: &str, resolve: &str| {
        bin()
            .args(["sync", "--yes", "--mode", mode, "--resolve", resolve])
            .arg(l.path())
            .arg(r.path())
            .output()
            .unwrap()
    };
    for (mode, resolve, message) in [
        ("two-way", "same.txt=keep-left", "Not a conflict: same.txt"),
        ("two-way", "NEW.TXT=keep-right", "Not a conflict: NEW.TXT"),
        ("mirror", "new.txt=keep-both", "Not a conflict: new.txt"),
        (
            "two-way",
            "k=keep-left",
            "Can't resolve k: it is a file on one side and a folder on the other.",
        ),
    ] {
        let out = sync(mode, resolve);
        assert_eq!(out.status.code(), Some(1), "{resolve}");
        assert_eq!(last_line(&stderr(&out)), message);
        assert!(!r.path().join("new.txt").exists());
    }
    assert!(r.path().join("k").is_dir());
}

#[test]
fn copy_deleted_on_an_item_not_deleted_exits_1_and_writes_nothing() {
    let data = tempfile::tempdir().unwrap();
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(l.path().join("a.txt"), b"a").unwrap();
    let run = |verb: &str, mode: &str, extra: &[&str]| {
        bin_in(data.path())
            .args([verb, "--mode", mode])
            .args(extra)
            .arg(l.path())
            .arg(r.path())
            .output()
            .unwrap()
    };
    let shown = stdout(&run("compare", "update", &[]));
    let device = shown
        .lines()
        .find_map(|l| l.strip_prefix("To: "))
        .and_then(|l| l.split("  ").next())
        .unwrap_or_else(|| panic!("no To line in:\n{shown}"));
    for mode in ["update", "two-way", "mirror"] {
        let out = run("sync", mode, &["--yes", "--copy-deleted", "a.txt"]);
        assert_eq!(out.status.code(), Some(1), "{mode}");
        assert_eq!(
            last_line(&stderr(&out)),
            format!("Not deleted on {device}: a.txt")
        );
        assert!(!r.path().join("a.txt").exists());
    }
}

#[test]
fn malformed_resolve_exits_1() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let out = bin()
        .args(["sync", "--yes", "--resolve", "a.txt=maybe"])
        .arg(l.path())
        .arg(r.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn a_renamed_folder_is_moved_unless_asked_not_to() {
    for (flag, line) in [
        (None, "Moved 1 file without copying."),
        (Some("--no-moves"), "Copied "),
    ] {
        let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir(l.path().join("old")).unwrap();
        fs::write(l.path().join("old/a.txt"), b"abc").unwrap();
        let sync = |flag: Option<&str>| {
            let out = bin()
                .args(["sync", "--yes", "--check-copies"])
                .args(flag)
                .arg(l.path())
                .arg(r.path())
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", stderr(&out));
            stdout(&out)
        };
        assert!(sync(None).contains("Checked 1 file against the original."));
        fs::rename(l.path().join("old"), l.path().join("new")).unwrap();
        let text = sync(flag);
        assert!(text.contains(line), "{flag:?}: {text}");
        assert_eq!(text.contains("Moved: 1 (3 B)"), flag.is_none(), "{text}");
        assert!(r.path().join("new/a.txt").exists() && !r.path().join("old").exists());
    }
}

#[test]
fn overwrite_keeps_nothing_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (l, r) = (dir.path().join("l"), dir.path().join("r"));
    for d in [&l, &r] {
        std::fs::create_dir(d).unwrap();
        std::fs::write(d.join("a.txt"), d.to_str().unwrap()).unwrap();
    }
    std::fs::write(l.join("a.txt"), "the new one").unwrap();
    std::fs::write(r.join("old.txt"), "old").unwrap();
    let out = bin_in(&dir.path().join("data"))
        .arg("sync")
        .args([&l, &r])
        .args(["--overwrite", "--yes"])
        .output()
        .unwrap();
    let text = stdout(&out);
    assert!(
        text.contains("Warning: 2 files will be deleted for good."),
        "{text}"
    );
    assert!(
        text.contains("Done. 0 copied, 1 replaced, 1 removed for good."),
        "{text}"
    );
    assert_eq!(std::fs::read(r.join("a.txt")).unwrap(), b"the new one");
    assert_eq!(std::fs::read_dir(&r).unwrap().count(), 1);
}
