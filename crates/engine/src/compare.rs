//! Compares two scanned trees into per-path actions (Mirror, Update and Two-way).

use crate::model::{Entry, Kind, Mode, PerSide, Present, Side};
use crate::paths::{Key, RelPath};
use crate::scan::{BlockReason, Tree};
use crate::state::{PairState, StateEntry};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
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
    /// The target already has this file under another path, and moves it.
    /// Produced only by `Selection`, for an item with [`Item::moved`].
    Move(Way),
    /// The other half of a [`Action::Move`]: the file on this side that is
    /// moved away.
    MoveAway(Side),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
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
    /// The other half of a move (see [`crate::moves::pair_moves`]). `action`
    /// stays what happens without it, for when the other half is left out.
    pub moved: Option<Box<Key>>,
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
    /// See [`Tree::holds_excluded`].
    pub holds_excluded: PerSide<BTreeSet<Key>>,
}

/// Compare two trees. Entries move into the items. A `state` the mode may
/// not use counts as none (ruling R18, see [`PairState`]).
pub fn compare(mode: Mode, left: Tree, right: Tree, state: Option<&PairState>) -> Comparison {
    let state = state.filter(|s| s.usable_by(mode));
    let counts = PerSide::new(distinct_keys(&left), distinct_keys(&right));
    let (mut left, mut right) = (left, right);
    // Paths with nothing but a blocked entry.
    let only_blocked: BTreeSet<Key> = [&left, &right]
        .into_iter()
        .flat_map(|t| t.blocked.keys())
        .filter(|k| !left.entries.contains_key(*k) && !right.entries.contains_key(*k))
        .cloned()
        .collect();
    let none_blocked = left.blocked.is_empty() && right.blocked.is_empty();
    let entries = merged(
        std::mem::take(&mut left.entries),
        std::mem::take(&mut right.entries),
    );
    let only_blocked = only_blocked.into_iter().map(|key| (key, None, None));
    let mut items = Vec::with_capacity(counts.left.max(counts.right) as usize);
    for (key, l, r) in entries.chain(only_blocked) {
        let blocked = if none_blocked {
            None
        } else {
            left.blocked_reason(&key)
                .or_else(|| right.blocked_reason(&key))
                .cloned()
        };
        let spell = |entry: &Option<Entry>, t: &Tree| {
            entry
                .as_ref()
                .map(|e| e.path.clone())
                .or_else(|| t.blocked.get(&key).map(|b| b.path.clone()))
        };
        let (lp, rp) = (spell(&l, &left), spell(&r, &right));
        let (mut path, mut alt) = match (lp, rp) {
            (Some(lp), Some(rp)) if lp != rp && nfc(&lp) != nfc(&rp) => {
                (lp, Some((Side::Right, rp)))
            }
            (Some(p), _) | (None, Some(p)) => (p, None),
            (None, None) => unreachable!("every key comes from an entry or a blocked path"),
        };
        // Only the item's own name counts as a case rename (ruling R6).
        let rename = match &alt {
            Some((_, rp)) if nfc_name(&path) != nfc_name(rp) => {
                rename_target(mode, &path, rp, state.and_then(|s| s.entries.get(&key)))
            }
            _ => None,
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
            None => decide(mode, &key, l.as_ref(), r.as_ref(), rename, state),
        };
        if action == Action::RenameCase(Side::Left)
            && let Some((_, right_spelling)) = alt.take()
        {
            // The right spelling wins, so it becomes `path`.
            alt = Some((Side::Left, std::mem::replace(&mut path, right_spelling)));
        }
        let item = Item {
            path,
            alt,
            left: l,
            right: r,
            action,
            note,
            moved: None,
        };
        items.push((key, item));
    }
    Comparison {
        mode,
        items: items.into_iter().collect(),
        had_state: state.is_some(),
        entries: counts,
        holds_excluded: PerSide::new(left.holds_excluded, right.holds_excluded),
    }
}

/// The entries of both sides in key order, those with the same key together.
fn merged(
    left: BTreeMap<Key, Entry>,
    right: BTreeMap<Key, Entry>,
) -> impl Iterator<Item = (Key, Option<Entry>, Option<Entry>)> {
    let (mut left, mut right) = (left.into_iter().peekable(), right.into_iter().peekable());
    std::iter::from_fn(move || {
        let first = match (left.peek(), right.peek()) {
            (Some((l, _)), Some((r, _))) => l.cmp(r),
            (Some(_), None) => Ordering::Less,
            (None, _) => Ordering::Greater,
        };
        match first {
            Ordering::Less => left.next().map(|(key, l)| (key, Some(l), None)),
            Ordering::Greater => right.next().map(|(key, r)| (key, None, Some(r))),
            Ordering::Equal => {
                let ((key, l), (_, r)) = left.next().zip(right.next())?;
                Some((key, Some(l), Some(r)))
            }
        }
    })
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

fn nfc_name(p: &RelPath) -> String {
    p.name().nfc().collect()
}

/// Which side's own name a case-only rename should rewrite, if any.
/// Mirror and Update always rewrite the right side. Two-way rewrites the side
/// that still has the stored spelling, and does nothing without a match.
fn rename_target(
    mode: Mode,
    left: &RelPath,
    right: &RelPath,
    stored: Option<&StateEntry>,
) -> Option<Side> {
    if mode != Mode::TwoWay {
        return Some(Side::Right);
    }
    let stored = nfc_name(&stored?.path);
    if stored == nfc_name(left) {
        Some(Side::Left)
    } else if stored == nfc_name(right) {
        Some(Side::Right)
    } else {
        None
    }
}

/// The action for one unblocked key. `rename` is the side to give a case-only
/// rename, when the item's own name differs and the mode allows renaming it.
fn decide(
    mode: Mode,
    key: &Key,
    l: Option<&Present>,
    r: Option<&Present>,
    rename: Option<Side>,
    state: Option<&PairState>,
) -> (Action, Option<Note>) {
    if mode == Mode::TwoWay {
        return decide_two_way(l, r, rename, state.and_then(|s| s.entries.get(key)));
    }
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
                match rename {
                    Some(side) => (Action::RenameCase(side), None),
                    None => (Action::Nothing, None),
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

/// Whether a present entry still matches what the last run stored for `side`.
fn unchanged(p: &Present, stored: &StateEntry, side: Side) -> bool {
    let meta = match side {
        Side::Left => &stored.left,
        Side::Right => &stored.right,
    };
    p.kind == stored.kind && (p.kind == Kind::Dir || p.meta.same_content(meta))
}

/// Spec 6.6: each side is compared with the stored state.
fn decide_two_way(
    l: Option<&Present>,
    r: Option<&Present>,
    rename: Option<Side>,
    stored: Option<&StateEntry>,
) -> (Action, Option<Note>) {
    let one_side = |side: Side, p: &Present| match stored {
        None => (Action::Copy(side_way(side)), None),
        Some(st) if unchanged(p, st, side) => (Action::Remove(side), None),
        Some(_) => (
            Action::Nothing,
            Some(Note::Conflict(ConflictKind::ChangedAndDeleted {
                deleted_on: side.other(),
            })),
        ),
    };
    match (l, r) {
        (None, None) => (Action::Nothing, None),
        (Some(l), None) => one_side(Side::Left, l),
        (None, Some(r)) => one_side(Side::Right, r),
        (Some(l), Some(r)) if l.kind != r.kind => (
            Action::Nothing,
            Some(Note::Conflict(ConflictKind::KindMismatch)),
        ),
        (Some(l), Some(r)) => {
            if l.kind == Kind::Dir || l.meta.same_content(&r.meta) {
                return match rename {
                    Some(side) => (Action::RenameCase(side), None),
                    None => (Action::Nothing, None),
                };
            }
            let Some(st) = stored else {
                return (Action::Nothing, Some(Note::Conflict(ConflictKind::BothNew)));
            };
            match (unchanged(l, st, Side::Left), unchanged(r, st, Side::Right)) {
                (false, true) => (Action::Replace(Way::ToRight), None),
                (true, false) => (Action::Replace(Way::ToLeft), None),
                _ => (
                    Action::Nothing,
                    Some(Note::Conflict(ConflictKind::BothChanged)),
                ),
            }
        }
    }
}

/// The way that copies from `side` to the other side.
fn side_way(side: Side) -> Way {
    match side {
        Side::Left => Way::ToRight,
        Side::Right => Way::ToLeft,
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
    fn row_at(mode: Mode, l: Spec, r: Spec, s: Option<Spec>, path: &str) -> (Action, Option<Note>) {
        let st = s.map(state_of);
        act(&compare(mode, tree(l), tree(r), st.as_ref()), path)
    }
    #[test]
    fn struct_variant_fields_serialize_in_camel_case() {
        let k = ConflictKind::ChangedAndDeleted {
            deleted_on: Side::Right,
        };
        let json = serde_json::to_value(k).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "changedAndDeleted": { "deletedOn": "right" } })
        );
        assert_eq!(serde_json::from_value::<ConflictKind>(json).unwrap(), k);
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
    fn a_folder_blocked_only_on_the_right_leaves_both_sides_alone() {
        // Review Focus 1, on the right. Its contents are unknown: nothing is
        // copied into it, and in Two-way the files the right "lacks" are
        // not removed from the left.
        let r = blocked(
            tree(&[("a/", 0, 0)]),
            "a",
            BlockReason::Unreadable {
                detail: "denied".into(),
            },
        );
        let l: Spec = &[("a/1.txt", 1, 100), ("a/2.txt", 1, 100)];
        let st = state_of(l);
        for (mode, state) in [
            (Mode::Mirror, None),
            (Mode::Update, Some(&st)),
            (Mode::TwoWay, Some(&st)),
        ] {
            let c = compare(mode, tree(l), r.clone(), state);
            for p in ["a", "a/1.txt", "a/2.txt"] {
                assert!(
                    matches!(
                        act(&c, p),
                        (
                            Action::Nothing,
                            Some(Note::Blocked(BlockReason::Unreadable { .. }))
                        )
                    ),
                    "{mode:?} {p}"
                );
            }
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
    #[test]
    fn two_way_table() {
        let s: Spec = &[("a", 1, 100)];
        let t = |l: Spec, r: Spec, st| row(Mode::TwoWay, l, r, st);
        assert_eq!(
            t(&[("a", 1, 100)], &[], None),
            (Action::Copy(Way::ToRight), None)
        );
        assert_eq!(
            t(&[], &[("a", 1, 100)], None),
            (Action::Copy(Way::ToLeft), None)
        );
        assert_eq!(
            t(&[("a", 1, 100)], &[("a", 2, 200)], None),
            (Action::Nothing, Some(Note::Conflict(ConflictKind::BothNew)))
        );
        assert_eq!(
            t(&[("a", 2, 200)], &[("a", 1, 100)], Some(s)),
            (Action::Replace(Way::ToRight), None)
        );
        assert_eq!(
            t(&[("a", 1, 100)], &[("a", 2, 200)], Some(s)),
            (Action::Replace(Way::ToLeft), None)
        );
        assert_eq!(
            t(&[("a", 1, 100)], &[], Some(s)),
            (Action::Remove(Side::Left), None)
        );
        assert_eq!(
            t(&[], &[("a", 1, 100)], Some(s)),
            (Action::Remove(Side::Right), None)
        );
        assert_eq!(
            t(&[("a", 2, 200)], &[("a", 3, 300)], Some(s)),
            (
                Action::Nothing,
                Some(Note::Conflict(ConflictKind::BothChanged))
            )
        );
        assert_eq!(
            t(&[("a", 2, 200)], &[("a", 2, 201)], Some(s)),
            (Action::Nothing, None)
        );
        assert_eq!(
            t(&[("a", 2, 200)], &[], Some(s)),
            (
                Action::Nothing,
                Some(Note::Conflict(ConflictKind::ChangedAndDeleted {
                    deleted_on: Side::Right
                }))
            )
        );
        assert_eq!(
            t(&[], &[("a", 2, 200)], Some(s)),
            (
                Action::Nothing,
                Some(Note::Conflict(ConflictKind::ChangedAndDeleted {
                    deleted_on: Side::Left
                }))
            )
        );
        assert_eq!(
            t(&[("a", 1, 100)], &[("a/", 0, 0)], Some(s)),
            (
                Action::Nothing,
                Some(Note::Conflict(ConflictKind::KindMismatch))
            )
        );
    }
    #[test]
    fn first_two_way_never_removes() {
        let c = compare(
            Mode::TwoWay,
            tree(&[("a", 1, 100), ("d/x", 1, 100)]),
            tree(&[("b", 1, 100), ("e/", 0, 0)]),
            None,
        );
        assert!(
            c.items
                .values()
                .all(|i| !matches!(i.action, Action::Remove(_)))
        );
    }
    #[test]
    fn two_way_ignores_state_written_by_update() {
        // Ruling R18: files pruned from a backup under Update must never be
        // removed from the originals by a later Two-way.
        let (l, r): (Spec, Spec) = (&[("a", 1, 100)], &[("b", 1, 100)]);
        let mut st = state_of(&[("a", 1, 100), ("b", 1, 100)]);
        st.written_by = Mode::Update;
        let c = compare(Mode::TwoWay, tree(l), tree(r), Some(&st));
        assert_eq!(act(&c, "a"), (Action::Copy(Way::ToRight), None));
        assert_eq!(act(&c, "b"), (Action::Copy(Way::ToLeft), None));
        assert!(!c.had_state);
        // Written by Two-way, the same state propagates the deletions.
        st.written_by = Mode::TwoWay;
        let c = compare(Mode::TwoWay, tree(l), tree(r), Some(&st));
        assert_eq!(act(&c, "a"), (Action::Remove(Side::Left), None));
        assert!(c.had_state);
    }
    #[test]
    fn update_reads_state_written_by_either_mode() {
        for written_by in [Mode::Update, Mode::TwoWay] {
            let mut st = state_of(&[("a", 1, 100)]);
            st.written_by = written_by;
            let c = compare(Mode::Update, tree(&[("a", 1, 100)]), tree(&[]), Some(&st));
            assert_eq!(
                act(&c, "a"),
                (Action::Nothing, Some(Note::DeletedOnRight)),
                "{written_by:?}"
            );
        }
    }
    #[test]
    fn new_file_with_state_is_copied() {
        let c = compare(
            Mode::TwoWay,
            tree(&[("b", 1, 100)]),
            tree(&[]),
            Some(&state_of(&[("a", 1, 100)])),
        );
        assert_eq!(act(&c, "b"), (Action::Copy(Way::ToRight), None));
    }
    #[test]
    fn deleted_on_both_sides_produces_no_item() {
        let c = compare(
            Mode::TwoWay,
            tree(&[]),
            tree(&[]),
            Some(&state_of(&[("a", 1, 100)])),
        );
        assert!(c.items.is_empty());
    }
    #[test]
    fn folder_removed_on_one_side_is_removed_on_the_other() {
        let c = compare(
            Mode::TwoWay,
            tree(&[("d/", 0, 0)]),
            tree(&[]),
            Some(&state_of(&[("d/", 0, 0)])),
        );
        assert_eq!(act(&c, "d"), (Action::Remove(Side::Left), None));
    }
    #[test]
    fn case_rename_on_one_side_propagates() {
        let c = compare(
            Mode::TwoWay,
            tree(&[("photo.jpg", 1, 100)]),
            tree(&[("Photo.jpg", 1, 100)]),
            Some(&state_of(&[("photo.jpg", 1, 100)])),
        );
        assert_eq!(act(&c, "photo.jpg"), (Action::RenameCase(Side::Left), None));
        let it = &c.items[&key("photo.jpg")];
        assert_eq!(it.path.as_str(), "Photo.jpg");
        assert_eq!(it.spelling(Side::Left).as_str(), "photo.jpg");
        assert_eq!(it.spelling(Side::Right).as_str(), "Photo.jpg");
    }
    #[test]
    fn case_difference_without_a_matching_state_spelling_is_nothing() {
        let l: Spec = &[("photo.jpg", 1, 100)];
        let r: Spec = &[("Photo.jpg", 1, 100)];
        assert_eq!(
            row_at(Mode::TwoWay, l, r, None, "photo.jpg"),
            (Action::Nothing, None)
        );
        let other: Spec = &[("PHOTO.jpg", 1, 100)];
        assert_eq!(
            row_at(Mode::TwoWay, l, r, Some(other), "photo.jpg"),
            (Action::Nothing, None)
        );
    }
    #[test]
    fn renamed_folder_is_one_rename_in_mirror() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Photos/a.jpg", 1, 100)]),
            tree(&[("photos/a.jpg", 1, 100)]),
            None,
        );
        assert_eq!(act(&c, "photos"), (Action::RenameCase(Side::Right), None));
        assert_eq!(act(&c, "photos/a.jpg"), (Action::Nothing, None));
        assert_eq!(
            c.items[&key("photos/a.jpg")].alt,
            Some((Side::Right, RelPath::new("photos/a.jpg")))
        );
    }
    #[test]
    fn child_with_its_own_case_difference_is_renamed_too() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Photos/A.jpg", 1, 100)]),
            tree(&[("photos/a.jpg", 1, 100)]),
            None,
        );
        assert_eq!(act(&c, "photos"), (Action::RenameCase(Side::Right), None));
        assert_eq!(
            act(&c, "photos/a.jpg"),
            (Action::RenameCase(Side::Right), None)
        );
    }
    #[test]
    fn renamed_folder_is_one_rename_in_two_way() {
        let c = compare(
            Mode::TwoWay,
            tree(&[("photos/a.jpg", 1, 100)]),
            tree(&[("Photos/a.jpg", 1, 100)]),
            Some(&state_of(&[("photos/a.jpg", 1, 100)])),
        );
        assert_eq!(act(&c, "photos"), (Action::RenameCase(Side::Left), None));
        assert_eq!(c.items[&key("photos")].path.as_str(), "Photos");
        assert_eq!(act(&c, "photos/a.jpg"), (Action::Nothing, None));
        assert_eq!(c.items[&key("photos/a.jpg")].path.as_str(), "photos/a.jpg");
    }
}
