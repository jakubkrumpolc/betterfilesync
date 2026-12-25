//! Paths inside a sync root, and the case/Unicode-insensitive matching key.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// A path inside a sync root: `/`-separated, spelled as on disk. `""` is the root.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RelPath(String);

impl RelPath {
    pub fn new(s: &str) -> RelPath {
        RelPath(s.replace('\\', "/").trim_matches('/').to_string())
    }

    pub fn root() -> RelPath {
        RelPath(String::new())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn join(&self, name: &str) -> RelPath {
        let name = RelPath::new(name);
        if self.0.is_empty() {
            name
        } else if name.0.is_empty() {
            self.clone()
        } else {
            RelPath(format!("{}/{}", self.0, name.0))
        }
    }

    pub fn parent(&self) -> Option<RelPath> {
        if self.0.is_empty() {
            return None;
        }
        Some(match self.0.rfind('/') {
            Some(i) => RelPath(self.0[..i].to_string()),
            None => RelPath::root(),
        })
    }

    pub fn name(&self) -> &str {
        match self.0.rfind('/') {
            Some(i) => &self.0[i + 1..],
            None => &self.0,
        }
    }

    pub fn depth(&self) -> usize {
        if self.0.is_empty() {
            0
        } else {
            self.0.matches('/').count() + 1
        }
    }

    pub fn key(&self) -> Key {
        Key(fold(&self.0))
    }

    /// The real filesystem path under `root`, long-path safe.
    pub fn to_os(&self, root: &Path) -> PathBuf {
        let mut p = long_path(root);
        for part in self.0.split('/').filter(|s| !s.is_empty()) {
            p.push(part);
        }
        p
    }
}

/// The matching rule for names: NFC, then lowercase.
pub(crate) fn fold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.nfc().collect::<String>().to_lowercase()
}

/// NFC + lowercase form of a [`RelPath`]. Ordering is component by component
/// (`/` sorts below every other character), so a folder's subtree is contiguous.
///
/// Serializes as its string. Deserializing folds the string the way
/// [`RelPath::key`] does, so a key spelled any other way (`"Photos"`, or a
/// row's `path`) still matches. Folding a key again changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Key(String);

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Key, D::Error> {
        let s = String::deserialize(d)?;
        Ok(RelPath::new(&s).key())
    }
}

impl Key {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The key of `name`, already folded, inside this folder. The same as
    /// folding the whole path: nothing combines with a `/` or looks past it.
    pub(crate) fn join_folded(&self, name: &str) -> Key {
        if self.0.is_empty() {
            return Key(name.to_string());
        }
        let mut key = String::with_capacity(self.0.len() + 1 + name.len());
        key.push_str(&self.0);
        key.push('/');
        key.push_str(name);
        Key(key)
    }

    /// True when equal to `ancestor` or a descendant of it.
    pub fn is_within(&self, ancestor: &Key) -> bool {
        ancestor.0.is_empty()
            || self.0 == ancestor.0
            || (self.0.len() > ancestor.0.len()
                && self.0.starts_with(&ancestor.0)
                && self.0.as_bytes()[ancestor.0.len()] == b'/')
    }

    /// From the parent up to the root (the root key is `""`).
    pub fn ancestors(&self) -> impl Iterator<Item = Key> {
        let mut cur = self.0.clone();
        let mut done = cur.is_empty();
        std::iter::from_fn(move || {
            if done {
                return None;
            }
            match cur.rfind('/') {
                Some(i) => cur.truncate(i),
                None => {
                    cur.clear();
                    done = true;
                }
            }
            Some(Key(cur.clone()))
        })
    }
}

impl Ord for Key {
    fn cmp(&self, other: &Key) -> Ordering {
        // Compare bytes with '/' ranked below every other character.
        let rank = |b: u8| if b == b'/' { 0u16 } else { b as u16 + 1 };
        let (a, b) = (self.0.as_bytes(), other.0.as_bytes());
        match a.iter().zip(b).position(|(x, y)| x != y) {
            Some(i) => rank(a[i]).cmp(&rank(b[i])),
            None => a.len().cmp(&b.len()),
        }
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Key) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Makes the path absolute and adds `\\?\` (or `\\?\UNC\`) once. Windows only;
/// elsewhere the path is returned unchanged.
#[cfg(windows)]
pub fn long_path(p: &Path) -> PathBuf {
    let s = p.as_os_str().to_string_lossy();
    if s.starts_with(r"\\?\") {
        return p.to_path_buf();
    }
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let s = abs.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{rest}"))
    } else {
        PathBuf::from(format!(r"\\?\{s}"))
    }
}

#[cfg(not(windows))]
pub fn long_path(p: &Path) -> PathBuf {
    p.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn key(s: &str) -> Key {
        RelPath::new(s).key()
    }
    #[test]
    fn key_ignores_case_and_unicode_form() {
        assert_eq!(key("Photos/Caf\u{e9}.JPG"), key("photos/cafe\u{301}.jpg"));
    }
    #[test]
    fn a_path_folds_the_same_part_by_part() {
        let names = [
            "Plain.TXT",
            "Caf\u{e9}",
            "Cafe\u{301}",
            "\u{338}starts with a combining mark",
            "\u{39f}\u{394}\u{39f}\u{3a3}",
            "\u{3a3}",
            "\u{130}stanbul",
            "\u{1100}\u{1161}",
            "\u{1161}\u{11a8}",
            ".\u{3a3}.",
        ];
        for a in names {
            for b in names {
                let whole = RelPath::root().join(a).join(b);
                let parts = key("").join_folded(&fold(a)).join_folded(&fold(b));
                assert_eq!(whole.key(), parts, "{a}/{b}");
            }
        }
    }
    #[test]
    fn relpath_normalizes_separators() {
        assert_eq!(RelPath::new("\\a\\b\\").as_str(), "a/b");
        assert_eq!(RelPath::new("").as_str(), "");
    }
    #[test]
    fn parent_name_depth() {
        let p = RelPath::new("a/b/c.txt");
        assert_eq!(p.parent(), Some(RelPath::new("a/b")));
        assert_eq!((p.name(), p.depth()), ("c.txt", 3));
        assert_eq!(RelPath::new("a").parent(), Some(RelPath::root()));
        assert_eq!(RelPath::root().parent(), None);
    }
    #[test]
    fn keys_sort_subtrees_together() {
        let mut ks = vec![key("a b"), key("a/z"), key("a")];
        ks.sort();
        assert_eq!(ks, [key("a"), key("a/z"), key("a b")]);
    }
    #[test]
    fn is_within_matches_whole_components() {
        assert!(key("Photos/2024/x.jpg").is_within(&key("photos")));
        assert!(key("a").is_within(&key("a")));
        assert!(!key("Photos2/x").is_within(&key("Photos")));
        assert!(key("anything").is_within(&RelPath::root().key()));
        assert_eq!(
            key("a/b/c").ancestors().collect::<Vec<_>>(),
            [key("a/b"), key("a"), key("")]
        );
    }
    #[test]
    fn deserialized_keys_are_folded() {
        let k: Key = serde_json::from_str(r#""Photos""#).unwrap();
        assert_eq!(k, key("photos"));
        assert!(key("photos/x").is_within(&k));
        let k: Key = serde_json::from_str(r#""\\Caf\u0065\u0301\\IMG.JPG\\""#).unwrap();
        assert_eq!(k.as_str(), "caf\u{e9}/img.jpg");
    }
    #[test]
    fn folding_is_idempotent() {
        for s in [
            "Photos/Caf\u{e9}.JPG",
            "Cafe\u{301}/X",
            "\u{130}stanbul",
            "\u{3a3}\u{391}\u{3a3}/\u{1f48}\u{394}\u{3a5}\u{3a3}\u{3a3}\u{395}\u{38e}\u{3a3}",
            "\u{1e9e}tra\u{df}e",
            "\u{212b}ngstr\u{f6}m",
            "\u{1c5}\u{1c4}",
            "a/b c/\u{1f4f7} photo \u{1f389}.jpg",
        ] {
            let k = key(s);
            let json = serde_json::to_string(&k).unwrap();
            let back: Key = serde_json::from_str(&json).unwrap();
            assert_eq!(back, k, "{s:?}");
            assert_eq!(RelPath::new(k.as_str()).key(), k, "{s:?}");
        }
    }
    #[cfg(windows)]
    #[test]
    fn long_path_adds_prefix_once() {
        assert_eq!(long_path(Path::new(r"C:\x")), PathBuf::from(r"\\?\C:\x"));
        assert_eq!(
            long_path(Path::new(r"\\server\share\x")),
            PathBuf::from(r"\\?\UNC\server\share\x")
        );
        assert_eq!(
            long_path(Path::new(r"\\?\C:\x")),
            PathBuf::from(r"\\?\C:\x")
        );
    }
    #[cfg(windows)]
    #[test]
    fn to_os_reaches_paths_over_260_chars() {
        let dir = tempfile::tempdir().unwrap();
        let rel = RelPath::new(&vec!["d".repeat(50); 6].join("/")).join("file.txt");
        let p = rel.to_os(dir.path());
        assert!(p.as_os_str().len() > 300);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"x");
    }
}
