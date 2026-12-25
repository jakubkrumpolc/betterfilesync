//! Names that are never synced, plus the user's own leave-out names.

use crate::paths::fold;

/// Names always left out, at any depth. Compared case-insensitively; `*` is the only wildcard.
pub const DEFAULT_EXCLUDES: &[&str] = &[
    "$RECYCLE.BIN",
    "System Volume Information",
    "Thumbs.db",
    ".filesync-restore",
    "*.filesync-tmp",
    "*.ffs_db",
    "*.ffs_tmp",
    "*.ffs_lock",
    "@eaDir",
    "#recycle",
    "#snapshot",
    "@Recycle",
    ".@__thumb",
    ".DS_Store",
    "._*",
];

/// Suffix of the temporary copies made while copying a file.
pub const TMP_SUFFIX: &str = ".filesync-tmp";

/// Prefix of the temporary copies' names.
pub const TMP_PREFIX: &str = ".~fs";

#[derive(Debug, Clone)]
pub struct Excludes {
    /// Folded patterns.
    patterns: Vec<String>,
}

impl Excludes {
    pub fn new(always_leave_out: &[String]) -> Excludes {
        let user = always_leave_out
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty() && !s.contains(['/', '\\']));
        let patterns = DEFAULT_EXCLUDES
            .iter()
            .copied()
            .chain(user)
            .map(fold)
            .collect();
        Excludes { patterns }
    }

    /// `name` is one entry's name (not a path).
    pub fn is_excluded(&self, name: &str) -> bool {
        self.is_excluded_folded(&fold(name))
    }

    /// The same for a name that is folded already.
    pub(crate) fn is_excluded_folded(&self, name: &str) -> bool {
        self.patterns.iter().any(|p| wildcard_match(p, name))
    }

    /// Whether `name` is one of the engine's own temporary copies: `.~fs`,
    /// 8 lowercase hex digits and `.filesync-tmp`, exactly as
    /// [`crate::fs::tmp_name`] makes them. Leftovers with such a name are
    /// deleted, so no other name counts; other names ending in the suffix are
    /// still left out by `*.filesync-tmp`, and left alone.
    pub fn is_tmp(name: &str) -> bool {
        name.strip_prefix(TMP_PREFIX)
            .and_then(|rest| rest.strip_suffix(TMP_SUFFIX))
            .is_some_and(|hex| {
                hex.len() == 8 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
    }
}

/// Whole-string match where `*` stands for any run of characters (including none).
fn wildcard_match(pattern: &str, name: &str) -> bool {
    let mut pieces = pattern.split('*');
    let first = pieces.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut pieces: Vec<&str> = pieces.collect();
    let Some(last) = pieces.pop() else {
        return rest.is_empty(); // no `*` in the pattern
    };
    for piece in pieces {
        match rest.find(piece) {
            Some(i) => rest = &rest[i + piece.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_list_matches_spec() {
        let ex = Excludes::new(&[]);
        for n in [
            "$RECYCLE.BIN",
            "System Volume Information",
            "Thumbs.db",
            ".filesync-restore",
            ".~fs0a1b2c3d.filesync-tmp",
            "x.ffs_db",
            "x.ffs_tmp",
            "x.ffs_lock",
            "@eaDir",
            "#recycle",
            "#snapshot",
            "@Recycle",
            ".@__thumb",
            ".DS_Store",
            "._IMG_0001.JPG",
        ] {
            assert!(ex.is_excluded(n), "{n}");
        }
    }
    #[test]
    fn matching_ignores_case() {
        let ex = Excludes::new(&[]);
        assert!(ex.is_excluded("thumbs.DB") && ex.is_excluded("SYNC.FFS_DB"));
    }
    #[test]
    fn ordinary_names_are_kept() {
        let ex = Excludes::new(&[]);
        for n in [
            "Thumbs.db.bak",
            "_IMG.JPG",
            "recycle",
            "eaDir",
            "photo.jpg",
            "a.filesync-tmp.txt",
        ] {
            assert!(!ex.is_excluded(n), "{n}");
        }
    }
    #[test]
    fn user_names_are_literal_except_star() {
        let ex = Excludes::new(&[
            "node_modules".into(),
            "Photos [2024]".into(),
            "*.tmp".into(),
            "  ".into(),
            "a/b".into(),
        ]);
        assert!(
            ex.is_excluded("Node_Modules")
                && ex.is_excluded("Photos [2024]")
                && ex.is_excluded("x.TMP")
        );
        assert!(!ex.is_excluded("Photos 2") && !ex.is_excluded("a/b") && !ex.is_excluded("b"));
    }
    #[test]
    fn tmp_names_are_recognized() {
        assert!(Excludes::is_tmp(".~fs0a1b2c3d.filesync-tmp"));
        assert!(!Excludes::is_tmp("notes.txt"));
    }

    #[test]
    fn only_the_engines_own_names_are_tmp() {
        // M3: a temporary file is deleted, so only names the engine makes count.
        for _ in 0..100 {
            assert!(Excludes::is_tmp(&crate::fs::tmp_name()));
        }
        assert!(Excludes::is_tmp(".~fs00000000.filesync-tmp"));
        assert!(Excludes::is_tmp(".~fsffffffff.filesync-tmp"));
        for n in [
            "notes.filesync-tmp",
            ".filesync-tmp",
            ".~fs.filesync-tmp",
            ".~fs0a1b2c3.filesync-tmp",
            ".~fs0a1b2c3d4.filesync-tmp",
            ".~fs0a1b2c3g.filesync-tmp",
            ".~fs0a1b2c3D.filesync-tmp",
            ".~FS0a1b2c3d.filesync-tmp",
            ".~fs0a1b2c3d.FILESYNC-TMP",
            "x.~fs0a1b2c3d.filesync-tmp",
            ".~fs0a1b2c3d.filesync-tmp.txt",
            ".~fs0a1b2c3d .filesync-tmp",
            ".~fs\u{e9}0a1b2c.filesync-tmp",
            ".~fs0a1b2c\u{e9}.filesync-tmp",
        ] {
            assert!(!Excludes::is_tmp(n), "{n}");
        }
        // Any other name with the suffix is still never synced.
        let ex = Excludes::new(&[]);
        assert!(ex.is_excluded("notes.filesync-tmp") && ex.is_excluded("NOTES.FILESYNC-TMP"));
    }
}
