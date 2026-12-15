//! Compares two scanned trees into per-path actions (Mirror and Update).

use crate::model::{Entry, Kind, Mode, PerSide, Present, Side};
use crate::paths::{Key, RelPath};
use crate::scan::{BlockReason, Tree};
use crate::state::PairState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    ToRight,
    ToLeft,
}

impl Way {
    pub fn source(self) -> Side {
        match self {
            Way::ToRight => Side::Left,
            Way::ToLeft => Side::Right,
        }
    }

    pub fn target(self) -> Side {
        self.source().other()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Nothing,
    Copy(Way),
    Replace(Way),
    Remove(Side),
    RenameCase(Side),
    /// Produced only by `Selection`.
    KeepBoth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictKind {
    BothNew,
    BothChanged,
    ChangedAndDeleted { deleted_on: Side },
    KindMismatch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Note {
    ReplacesNewer,
    NewerOnRight,
    DeletedOnRight,
    KindMismatch,
    Conflict(ConflictKind),
    Blocked(BlockReason),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// The left side's spelling when the left side has the item.
    pub path: RelPath,
    /// Set only when the sides spell the path differently (NFC forms differ):
    /// the side whose spelling differs from `path`, and that spelling.
    pub alt: Option<(Side, RelPath)>,
    pub left: Option<Present>,
    pub right: Option<Present>,
    pub action: Action,
    pub note: Option<Note>,
}

impl Item {
    pub fn spelling(&self, side: Side) -> &RelPath {
        match &self.alt {
            Some((s, p)) if *s == side => p,
            _ => &self.path,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub mode: Mode,
    pub items: BTreeMap<Key, Item>,
    pub had_state: bool,
    /// Distinct keys per tree, blocked ones included.
    pub entries: PerSide<u64>,
}

/// Compare two trees. Entries move into the items.
pub fn compare(mode: Mode, left: Tree, right: Tree, state: Option<&PairState>) -> Comparison {
    if mode == Mode::TwoWay {
        todo!("Two-way compare arrives in Task 5");
    }
    let counts = PerSide::new(distinct_keys(&left), distinct_keys(&right));
    let keys: BTreeSet<Key> = [&left, &right]
        .into_iter()
        .flat_map(|t| t.entries.keys().chain(t.blocked.keys()))
        .cloned()
        .collect();
    let (mut left, mut right) = (left, right);
    let mut items = BTreeMap::new();
    for key in keys {
        let blocked = left
            .blocked_reason(&key)
            .or_else(|| right.blocked_reason(&key))
            .cloned();
        let l = left.entries.remove(&key);
        let r = right.entries.remove(&key);
        let spell = |entry: &Option<Entry>, t: &Tree| {
            entry
                .as_ref()
                .map(|e| e.path.clone())
                .or_else(|| t.blocked.get(&key).map(|b| b.path.clone()))
        };
        let (lp, rp) = (spell(&l, &left), spell(&r, &right));
        let (path, alt) = match (lp, rp) {
            (Some(lp), Some(rp)) if nfc(&lp) != nfc(&rp) => (lp, Some((Side::Right, rp))),
            (Some(p), _) | (None, Some(p)) => (p, None),
            (None, None) => unreachable!("every key comes from an entry or a blocked path"),
        };
        let present = |e: Option<Entry>| {
            e.map(|e| Present {
                kind: e.kind,
                meta: e.meta,
            })
        };
        let (l, r) = (present(l), present(r));
        let (action, note) = match blocked {
            Some(reason) => (Action::Nothing, Some(Note::Blocked(reason))),
            None => decide(mode, &key, l.as_ref(), r.as_ref(), alt.is_some(), state),
        };
        items.insert(
            key,
            Item {
                path,
                alt,
                left: l,
                right: r,
                action,
                note,
            },
        );
    }
    Comparison {
        mode,
        items,
        had_state: state.is_some(),
        entries: counts,
    }
}

fn distinct_keys(t: &Tree) -> u64 {
    let extra = t
        .blocked
        .keys()
        .filter(|k| !t.entries.contains_key(*k))
        .count();
    (t.entries.len() + extra) as u64
}

fn nfc(p: &RelPath) -> String {
    p.as_str().nfc().collect()
}

/// The action for one unblocked key under Mirror or Update.
fn decide(
    mode: Mode,
    key: &Key,
    l: Option<&Present>,
    r: Option<&Present>,
    spelled_differently: bool,
    state: Option<&PairState>,
) -> (Action, Option<Note>) {
    let mirror = mode == Mode::Mirror;
    match (l, r) {
        (None, None) => (Action::Nothing, None),
        (Some(_), None) => {
            if !mirror && state.is_some_and(|s| s.entries.contains_key(key)) {
                (Action::Nothing, Some(Note::DeletedOnRight))
            } else {
                (Action::Copy(Way::ToRight), None)
            }
        }
        (None, Some(_)) if mirror => (Action::Remove(Side::Right), None),
        (None, Some(_)) => (Action::Nothing, None),
        (Some(l), Some(r)) if l.kind != r.kind => {
            if mirror {
                (Action::Replace(Way::ToRight), None)
            } else {
                (Action::Nothing, Some(Note::KindMismatch))
            }
        }
        (Some(l), Some(r)) => {
            let same = l.kind == Kind::Dir || l.meta.same_content(&r.meta);
            if same {
                if spelled_differently {
                    (Action::RenameCase(Side::Right), None)
                } else {
                    (Action::Nothing, None)
                }
            } else if r.meta.newer_than(&l.meta) {
                if mirror {
                    (Action::Replace(Way::ToRight), Some(Note::ReplacesNewer))
                } else {
                    (Action::Nothing, Some(Note::NewerOnRight))
                }
            } else {
                (Action::Replace(Way::ToRight), None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;

    fn row(mode: Mode, l: Spec, r: Spec, s: Option<Spec>) -> (Action, Option<Note>) {
        let st = s.map(state_of);
        act(&compare(mode, tree(l), tree(r), st.as_ref()), "a")
    }
    #[test]
    fn mirror_table() {
        assert_eq!(
            row(Mode::Mirror, &[("a", 1, 100)], &[], None),
            (Action::Copy(Way::ToRight), None)
        );
        assert_eq!(
            row(Mode::Mirror, &[], &[("a", 1, 100)], None),
            (Action::Remove(Side::Right), None)
        );
        assert_eq!(
            row(Mode::Mirror, &[("a", 1, 200)], &[("a", 2, 100)], None),
            (Action::Replace(Way::ToRight), None)
        );
        assert_eq!(
            row(Mode::Mirror, &[("a", 1, 100)], &[("a", 2, 200)], None),
            (Action::Replace(Way::ToRight), Some(Note::ReplacesNewer))
        );
        assert_eq!(
            row(Mode::Mirror, &[("a", 5, 100)], &[("a", 6, 101)], None),
            (Action::Replace(Way::ToRight), None)
        );
        assert_eq!(
            row(Mode::Mirror, &[("a", 5, 100)], &[("a", 5, 102)], None),
            (Action::Nothing, None)
        );
    }
    #[test]
    fn update_table() {
        let s: Spec = &[("a", 1, 100)];
        assert_eq!(
            row(Mode::Update, &[("a", 1, 100)], &[], None),
            (Action::Copy(Way::ToRight), None)
        );
        assert_eq!(
            row(Mode::Update, &[("a", 1, 100)], &[], Some(s)),
            (Action::Nothing, Some(Note::DeletedOnRight))
        );
        assert_eq!(
            row(Mode::Update, &[("a", 2, 200)], &[], Some(s)),
            (Action::Nothing, Some(Note::DeletedOnRight))
        );
        assert_eq!(
            row(Mode::Update, &[], &[("a", 1, 100)], None),
            (Action::Nothing, None)
        );
        assert_eq!(
            row(Mode::Update, &[("a", 1, 200)], &[("a", 2, 100)], None),
            (Action::Replace(Way::ToRight), None)
        );
        assert_eq!(
            row(Mode::Update, &[("a", 1, 100)], &[("a", 2, 200)], None),
            (Action::Nothing, Some(Note::NewerOnRight))
        );
        assert_eq!(
            row(Mode::Update, &[("a", 5, 100)], &[("a", 6, 101)], None),
            (Action::Replace(Way::ToRight), None)
        );
    }
    #[test]
    fn folders_follow_the_same_rules() {
        assert_eq!(
            row(Mode::Mirror, &[("a/", 0, 0)], &[], None),
            (Action::Copy(Way::ToRight), None)
        );
        assert_eq!(
            row(Mode::Mirror, &[], &[("a/", 0, 0)], None),
            (Action::Remove(Side::Right), None)
        );
        assert_eq!(
            row(Mode::Update, &[], &[("a/", 0, 0)], None),
            (Action::Nothing, None)
        );
        assert_eq!(
            row(Mode::Mirror, &[("a/", 0, 100)], &[("a/", 0, 900)], None),
            (Action::Nothing, None)
        );
    }
    #[test]
    fn mirror_and_update_never_act_on_the_left() {
        let l: Spec = &[
            ("same", 1, 100),
            ("new", 1, 100),
            ("chg", 1, 200),
            ("older", 1, 100),
            ("Case", 1, 100),
            ("d/x", 1, 100),
            ("k", 1, 100),
        ];
        let r: Spec = &[
            ("same", 1, 100),
            ("chg", 2, 100),
            ("older", 2, 200),
            ("case", 1, 100),
            ("gone", 1, 100),
            ("e/", 0, 0),
            ("k/", 0, 0),
        ];
        for mode in [Mode::Mirror, Mode::Update] {
            let c = compare(mode, tree(l), tree(r), Some(&state_of(&[("new", 1, 100)])));
            for it in c.items.values() {
                assert!(
                    !matches!(
                        it.action,
                        Action::Copy(Way::ToLeft)
                            | Action::Replace(Way::ToLeft)
                            | Action::Remove(Side::Left)
                            | Action::RenameCase(Side::Left)
                    ),
                    "{mode:?} {:?}",
                    it.path
                );
            }
        }
    }
    #[test]
    fn case_only_difference_is_a_rename_to_the_left_spelling() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Photo.JPG", 1, 100)]),
            tree(&[("photo.jpg", 1, 100)]),
            None,
        );
        assert_eq!(
            act(&c, "photo.jpg"),
            (Action::RenameCase(Side::Right), None)
        );
        assert_eq!(c.items[&key("photo.jpg")].path.as_str(), "Photo.JPG");
        let c = compare(
            Mode::Mirror,
            tree(&[("Photo.JPG", 2, 200)]),
            tree(&[("photo.jpg", 1, 100)]),
            None,
        );
        assert_eq!(act(&c, "photo.jpg"), (Action::Replace(Way::ToRight), None));
    }
    #[test]
    fn spelling_carries_the_other_sides_name() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Photo.JPG", 1, 100)]),
            tree(&[("photo.jpg", 1, 100)]),
            None,
        );
        let it = &c.items[&key("photo.jpg")];
        assert_eq!(it.alt, Some((Side::Right, RelPath::new("photo.jpg"))));
        assert_eq!(it.spelling(Side::Left).as_str(), "Photo.JPG");
        assert_eq!(it.spelling(Side::Right).as_str(), "photo.jpg");
        let c = compare(
            Mode::Mirror,
            tree(&[("a", 1, 100)]),
            tree(&[("a", 1, 100)]),
            None,
        );
        assert_eq!(c.items[&key("a")].alt, None);
    }
    #[test]
    fn unicode_form_difference_is_the_same_file() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Caf\u{e9}.txt", 1, 100)]),
            tree(&[("Cafe\u{301}.txt", 1, 100)]),
            None,
        );
        assert_eq!(act(&c, "caf\u{e9}.txt"), (Action::Nothing, None));
        assert_eq!(c.items[&key("caf\u{e9}.txt")].alt, None);
    }
    #[test]
    fn kind_mismatch() {
        assert_eq!(
            row(Mode::Mirror, &[("a", 1, 100)], &[("a/", 0, 0)], None),
            (Action::Replace(Way::ToRight), None)
        );
        assert_eq!(
            row(Mode::Update, &[("a", 1, 100)], &[("a/", 0, 0)], None),
            (Action::Nothing, Some(Note::KindMismatch))
        );
    }
    #[test]
    fn blocked_folders_leave_both_sides_alone() {
        let l = blocked(
            tree(&[("a/", 0, 0)]),
            "a",
            BlockReason::Unreadable {
                detail: "denied".into(),
            },
        );
        let c = compare(
            Mode::Mirror,
            l,
            tree(&[("a/1.txt", 1, 100), ("a/2.txt", 1, 100)]),
            None,
        );
        for p in ["a", "a/1.txt", "a/2.txt"] {
            assert!(
                matches!(
                    act(&c, p),
                    (
                        Action::Nothing,
                        Some(Note::Blocked(BlockReason::Unreadable { .. }))
                    )
                ),
                "{p}"
            );
        }
    }
    #[test]
    fn name_clash_leaves_the_other_side_alone() {
        let c = compare(
            Mode::Mirror,
            blocked(tree(&[]), "Caf\u{e9}.txt", BlockReason::NameClash),
            tree(&[("CAF\u{c9}.txt", 1, 100)]),
            None,
        );
        assert_eq!(
            act(&c, "caf\u{e9}.txt"),
            (Action::Nothing, Some(Note::Blocked(BlockReason::NameClash)))
        );
    }
    #[test]
    fn counts_entries_per_side() {
        let c = compare(Mode::Mirror, tree(&[("d/x", 1, 100)]), tree(&[]), None);
        assert_eq!(
            (c.entries.left, c.entries.right, c.had_state),
            (2, 0, false)
        );
    }
    #[test]
    fn blocked_entry_counts_once() {
        let l = blocked(tree(&[("a/", 0, 0)]), "a", BlockReason::Link);
        let c = compare(Mode::Mirror, l, tree(&[]), None);
        assert_eq!(c.entries.left, 1);
    }
}
