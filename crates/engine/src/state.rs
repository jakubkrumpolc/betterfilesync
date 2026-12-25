//! Per-pair sync state: what was in sync after the last run, how the next
//! state follows from a run, and the on-disk store.

use crate::compare::{Action, Comparison, Item, Note};
use crate::exec::{OpOutcome, RunReport};
use crate::model::{Kind, Meta, Mode, Present, Side};
use crate::paths::{Key, RelPath};
use crate::plan::{OpKind, Plan};
use crate::selection::Selection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The state file's format. `FSS1` files, from before `written_by`, load as
/// no state.
const MAGIC: &[u8; 4] = b"FSS3";
/// From before 0.3.0: the same, but see [`PairState::exact`].
const INEXACT: &[u8; 4] = b"FSS2";

/// What was in sync after the last Two-way or Update run.
///
/// Ruling R18: the state records the mode that wrote it, and Two-way uses
/// only state written by Two-way. State written by Update counts as absent,
/// so Two-way follows its first-sync rules and removes nothing: a file
/// pruned from a backup under Update must never be removed from the
/// original by a later Two-way. Update may use state written by Two-way: it
/// only uses state to recognise files deleted on the right.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairState {
    /// The mode of the run that stored this state.
    pub written_by: Mode,
    pub entries: BTreeMap<Key, StateEntry>,
    /// False for a state from before 0.3.0. Written by Update, it also has
    /// files that were deleted on the left long ago and only stayed on the
    /// right, so Update can't tell by it which files were moved just now.
    #[serde(skip, default = "exact")]
    pub exact: bool,
}

fn exact() -> bool {
    true
}

/// This key was present and in sync on both sides after the last run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateEntry {
    pub path: RelPath,
    pub kind: Kind,
    pub left: Meta,
    pub right: Meta,
}

impl PairState {
    /// No entries yet.
    pub fn new(written_by: Mode) -> PairState {
        PairState {
            written_by,
            entries: BTreeMap::new(),
            exact: true,
        }
    }

    /// Whether a compare or run in `mode` may use this state (ruling R18).
    pub fn usable_by(&self, mode: Mode) -> bool {
        match mode {
            Mode::TwoWay => self.written_by == Mode::TwoWay,
            Mode::Mirror | Mode::Update => true,
        }
    }

    fn swapped(mut self) -> PairState {
        for e in self.entries.values_mut() {
            std::mem::swap(&mut e.left, &mut e.right);
        }
        self
    }
}

/// Names a pair of locations regardless of which one is on the left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairKey {
    pub id: String,
    /// True when the caller's left location sorts after its right one, so the
    /// stored state has its sides exchanged.
    pub swapped: bool,
}

impl PairKey {
    pub fn new(left_id: &str, right_id: &str) -> PairKey {
        let (min, max) = if left_id <= right_id {
            (left_id, right_id)
        } else {
            (right_id, left_id)
        };
        let hash = blake3::hash(format!("{min}\n{max}").as_bytes()).to_hex();
        PairKey {
            id: hash[..32].to_string(),
            swapped: left_id > right_id,
        }
    }
}

/// Keeps one state file per pair in `data_dir/pairs`.
#[derive(Debug, Clone)]
pub struct StateStore {
    dir: PathBuf,
}

impl StateStore {
    pub fn new(data_dir: &Path) -> StateStore {
        StateStore {
            dir: data_dir.join("pairs"),
        }
    }

    fn file(&self, key: &PairKey) -> PathBuf {
        self.dir.join(format!("{}.state", key.id))
    }

    /// `None` when the file is missing, unreadable or not ours.
    pub fn load(&self, key: &PairKey) -> Option<PairState> {
        let bytes = std::fs::read(self.file(key)).ok()?;
        let (body, exact) = match bytes.strip_prefix(MAGIC.as_slice()) {
            Some(body) => (body, true),
            None => (bytes.strip_prefix(INEXACT.as_slice())?, false),
        };
        let mut state: PairState = postcard::from_bytes(body).ok()?;
        state.exact = exact;
        Some(if key.swapped { state.swapped() } else { state })
    }

    /// Writes a temporary file, then renames it over the old state. This is
    /// the app's own file, so replacing it is fine.
    pub fn save(&self, key: &PairKey, s: &PairState) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let stored = if key.swapped {
            s.clone().swapped()
        } else {
            s.clone()
        };
        let body = postcard::to_stdvec(&stored).map_err(io::Error::other)?;
        let file = self.file(key);
        let tmp = file.with_extension("state.tmp");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(MAGIC)?;
        f.write_all(&body)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &file).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }
}

fn entry(path: &RelPath, kind: Kind, left: Meta, right: Meta) -> StateEntry {
    StateEntry {
        path: path.clone(),
        kind,
        left,
        right,
    }
}

fn metas(item: &Item) -> Option<(&Present, &Present)> {
    Some((item.left.as_ref()?, item.right.as_ref()?))
}

/// The state entry for an item whose ops all ended `Done`, if it has one.
fn completed_entry(item: &Item, action: Action) -> Option<StateEntry> {
    match action {
        Action::Copy(way) | Action::Replace(way) | Action::Move(way) => {
            let src = way.source();
            let p = match src {
                Side::Left => item.left.as_ref()?,
                Side::Right => item.right.as_ref()?,
            };
            Some(entry(item.spelling(src), p.kind, p.meta, p.meta))
        }
        Action::RenameCase(side) => {
            let (l, r) = metas(item)?;
            Some(entry(item.spelling(side.other()), l.kind, l.meta, r.meta))
        }
        Action::KeepBoth => {
            let (l, _) = metas(item)?;
            Some(entry(item.spelling(Side::Left), l.kind, l.meta, l.meta))
        }
        Action::Remove(_) | Action::MoveAway(_) | Action::Nothing => None,
    }
}

/// True when `key` lies strictly inside a left-out or blocked folder, where
/// nothing was compared, so its old entry stays.
fn has_skipped_ancestor(key: &Key, sel: &Selection, blocked: &[&Key]) -> bool {
    key.ancestors()
        .any(|a| sel.left_out.contains(&a) || blocked.contains(&&a))
}

/// The state to store after a run. An item whose ops all ended `Done` gets
/// the entry its action leaves. One with an op that did not keeps its old
/// entry, except:
/// - ruling R14, in every mode: when one of its copies moved the file at its
///   target into the restore folder but did not end `Done`
///   ([`RunReport::moved_aside`]), the target may now have no file, so the
///   item gets no entry. In Two-way the old entry would read that missing
///   file as deleted there, a conflict; with none, the next compare copies
///   the file again.
/// - rulings R11 and R11a, in Update: a copy that ended `Skipped` drops the
///   entry too; one that ended `NotRun` keeps it.
///
/// In Update, an item that is on the right only and had no op gets no entry
/// either: it is no longer in sync, but kept there. With its old entry, a
/// later compare would take a file like it for the same one, just moved. A
/// move that is left out keeps the entries it needs the next time.
///
/// An `old` state the run's mode may not use (ruling R18) counts as none, so
/// none of its entries are kept. The new state is written by `cmp.mode`.
pub fn next_state(
    old: Option<&PairState>,
    cmp: &Comparison,
    sel: &Selection,
    plan: &Plan,
    report: &RunReport,
) -> PairState {
    let old = old.filter(|o| o.usable_by(cmp.mode));
    let mut ops_of: BTreeMap<&Key, Vec<usize>> = BTreeMap::new();
    // A move also decides what becomes of the path it takes the file from.
    let moved_from: BTreeMap<Key, usize> = plan
        .ops
        .iter()
        .filter_map(|op| match &op.kind {
            OpKind::Move { from, .. } => Some((from.key(), op.id)),
            _ => None,
        })
        .collect();
    for op in &plan.ops {
        ops_of.entry(&op.key).or_default().push(op.id);
    }
    for (key, &id) in &moved_from {
        ops_of.entry(key).or_default().push(id);
    }
    let old_entry = |k: &Key| old.and_then(|o| o.entries.get(k));
    let moving: BTreeSet<Key> = cmp
        .items
        .iter()
        .filter(|(_, item)| item.moved.is_some())
        .flat_map(|(key, _)| key.ancestors().chain([key.clone()]))
        .collect();
    let only_kept = |key: &Key, item: &Item| {
        cmp.mode == Mode::Update
            && item.left.is_none()
            && item.right.is_some()
            && !moving.contains(key)
    };
    let mut next = PairState::new(cmp.mode);
    let mut blocked: Vec<&Key> = Vec::new();
    for (key, item) in &cmp.items {
        let keep_old = || old_entry(key).cloned();
        let new = if matches!(item.note, Some(Note::Blocked(_))) {
            blocked.push(key);
            keep_old()
        } else if only_kept(key, item) && !ops_of.contains_key(key) {
            None
        } else if sel.is_left_out(key) {
            keep_old()
        } else if let Some(ops) = ops_of.get(key) {
            let all_done = ops.iter().all(|&id| report.outcomes[id] == OpOutcome::Done);
            if all_done {
                completed_entry(item, sel.effective_action(item))
            } else if ops
                .iter()
                .any(|id| report.moved_aside.contains(id) && plan.ops[*id].key == *key)
            {
                // R14: the target's file went into the restore folder and the
                // copy never took its place, so the target may have no file.
                // An old entry would read that as a deletion there.
                None
            } else if cmp.mode == Mode::Update
                && ops.iter().any(|&id| {
                    matches!(plan.ops[id].kind, OpKind::Copy { .. })
                        && matches!(report.outcomes[id], OpOutcome::Skipped { .. })
                })
            {
                // A skipped replace may have left the destination without the
                // file. Keeping the old entry would read that as a deletion
                // (R11). A copy that ended `NotRun` and moved nothing aside
                // (R14) changed nothing, so its entry stays (R11a).
                None
            } else {
                keep_old()
            }
        } else if item.action == Action::Nothing && item.note.is_none() {
            match metas(item) {
                Some((l, r)) => Some(entry(&item.path, l.kind, l.meta, r.meta)),
                None => keep_old(),
            }
        } else {
            keep_old()
        };
        if let Some(e) = new {
            next.entries.insert(key.clone(), e);
        }
    }
    if let Some(old) = old {
        for (key, e) in &old.entries {
            if !cmp.items.contains_key(key) && has_skipped_ancestor(key, sel, &blocked) {
                next.entries.insert(key.clone(), e.clone());
            }
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::{Action, Note, compare};
    use crate::exec::OpOutcome;
    use crate::fs::ProblemKind;
    use crate::model::{Mode, PerSide};
    use crate::plan::{Op, PlanOptions, build_plan};
    use crate::selection::Selection;
    use crate::testutil::*;

    fn labels() -> PlanOptions {
        PlanOptions {
            labels: PerSide::new("L".into(), "R".into()),
        }
    }
    fn run(
        mode: Mode,
        l: Spec,
        r: Spec,
        old: Option<&PairState>,
        sel: &Selection,
        f: impl Fn(&Op) -> OpOutcome,
    ) -> PairState {
        let c = compare(mode, tree(l), tree(r), old);
        let p = build_plan(&c, sel, &labels());
        next_state(old, &c, sel, &p, &report(&p, f))
    }
    fn skipped(_: &Op) -> OpOutcome {
        OpOutcome::Skipped {
            kind: ProblemKind::Other,
            detail: "x".into(),
        }
    }

    #[test]
    fn records_same_and_completed_items() {
        let st = state_of(&[("same", 1, 100)]);
        let next = run(
            Mode::TwoWay,
            &[("same", 1, 100), ("new", 2, 100)],
            &[("same", 1, 100)],
            Some(&st),
            &Selection::default(),
            |_| OpOutcome::Done,
        );
        assert_eq!(keys_of(&next), ["new", "same"]);
        assert_eq!(next.entries[&key("new")].right, m(2, 100));
    }
    #[test]
    fn completed_removals_drop_entries() {
        let st = state_of(&[("a", 1, 100), ("b", 1, 100)]);
        let next = run(
            Mode::TwoWay,
            &[("b", 1, 100)],
            &[("a", 1, 100), ("b", 1, 100)],
            Some(&st),
            &Selection::default(),
            |_| OpOutcome::Done,
        );
        assert_eq!(keys_of(&next), ["b"]);
    }
    #[test]
    fn unfinished_ops_keep_the_old_entry() {
        let st = state_of(&[("a", 1, 100)]);
        for outcome in [
            OpOutcome::NotRun,
            OpOutcome::Skipped {
                kind: ProblemKind::InUse,
                detail: String::new(),
            },
        ] {
            let next = run(
                Mode::TwoWay,
                &[("a", 2, 200)],
                &[("a", 1, 100)],
                Some(&st),
                &Selection::default(),
                |_| outcome.clone(),
            );
            assert_eq!(next.entries[&key("a")].left, m(1, 100));
        }
    }
    #[test]
    fn update_deletions_survive_a_failed_run() {
        // Review Focus 4
        let st = state_of(&[("a", 1, 100), ("b", 1, 100)]);
        let next = run(
            Mode::Update,
            &[("a", 1, 100), ("b", 2, 200)],
            &[("b", 1, 100)],
            Some(&st),
            &Selection::default(),
            skipped,
        );
        let again = compare(
            Mode::Update,
            tree(&[("a", 1, 100), ("b", 2, 200)]),
            tree(&[("b", 1, 100)]),
            Some(&next),
        );
        assert_eq!(
            act(&again, "a"),
            (Action::Nothing, Some(Note::DeletedOnRight))
        );
    }
    #[test]
    fn update_drops_the_entry_of_a_failed_copy() {
        // R11: a failed Replace may have left the destination without the file.
        let st = state_of(&[("a", 1, 100)]);
        let next = run(
            Mode::Update,
            &[("a", 2, 200)],
            &[("a", 1, 100)],
            Some(&st),
            &Selection::default(),
            skipped,
        );
        assert!(!next.entries.contains_key(&key("a")));
    }
    #[test]
    fn update_keeps_the_entry_of_a_copy_that_did_not_run() {
        // R11a: a copy that ended NotRun (cancel, full disk, held back) moved
        // nothing, so the deletion on the right is still remembered.
        let st = state_of(&[("a", 1, 100)]);
        let mut sel = Selection::default();
        sel.opted_in.insert(key("a"));
        let next = run(Mode::Update, &[("a", 1, 100)], &[], Some(&st), &sel, |_| {
            OpOutcome::NotRun
        });
        assert_eq!(next.entries[&key("a")].left, m(1, 100));
        let again = compare(Mode::Update, tree(&[("a", 1, 100)]), tree(&[]), Some(&next));
        assert_eq!(
            act(&again, "a"),
            (Action::Nothing, Some(Note::DeletedOnRight))
        );
    }
    #[test]
    fn a_copy_that_moved_its_target_aside_drops_the_entry() {
        // R14, Two-way: the replace moved the right's `a` into the restore
        // folder, then failed. Keeping the old entry would make the missing
        // file a deletion on the right; without one, `a` is copied again.
        let st = state_of(&[("a", 1, 100)]);
        let sel = Selection::default();
        let c = compare(
            Mode::TwoWay,
            tree(&[("a", 2, 200)]),
            tree(&[("a", 1, 100)]),
            Some(&st),
        );
        let p = build_plan(&c, &sel, &labels());
        let mut rep = report(&p, skipped);
        let not_moved = next_state(Some(&st), &c, &sel, &p, &rep);
        assert_eq!(not_moved.entries[&key("a")].right, m(1, 100));
        rep.moved_aside.insert(p.ops[0].id);
        let next = next_state(Some(&st), &c, &sel, &p, &rep);
        assert!(!next.entries.contains_key(&key("a")));
        let again =
            |st: &PairState| compare(Mode::TwoWay, tree(&[("a", 2, 200)]), tree(&[]), Some(st));
        assert_eq!(
            act(&again(&next), "a"),
            (Action::Copy(crate::compare::Way::ToRight), None)
        );
        assert_eq!(
            act(&again(&not_moved), "a").1,
            Some(Note::Conflict(
                crate::compare::ConflictKind::ChangedAndDeleted {
                    deleted_on: Side::Right
                }
            ))
        );
    }
    #[test]
    fn a_copy_that_moved_its_target_aside_drops_the_entry_even_if_not_run() {
        // R14 comes before R11a: an Update copy that moved its target aside,
        // then ended `NotRun` (a later attempt was cancelled), keeps no entry.
        let st = state_of(&[("a", 1, 100)]);
        let sel = Selection::default();
        let c = compare(
            Mode::Update,
            tree(&[("a", 2, 200)]),
            tree(&[("a", 1, 100)]),
            Some(&st),
        );
        let p = build_plan(&c, &sel, &labels());
        let mut rep = report(&p, |_| OpOutcome::NotRun);
        assert!(
            next_state(Some(&st), &c, &sel, &p, &rep)
                .entries
                .contains_key(&key("a"))
        );
        rep.moved_aside.insert(p.ops[0].id);
        assert!(
            !next_state(Some(&st), &c, &sel, &p, &rep)
                .entries
                .contains_key(&key("a"))
        );
    }
    #[test]
    fn left_out_and_conflicting_keys_keep_old_entries() {
        let st = state_of(&[("d/x", 1, 100), ("c", 1, 100)]);
        let mut sel = Selection::default();
        sel.left_out.insert(key("d"));
        let next = run(
            Mode::TwoWay,
            &[("c", 2, 200)],
            &[("c", 3, 300)],
            Some(&st),
            &sel,
            |_| OpOutcome::Done,
        );
        assert_eq!(keys_of(&next), ["c", "d/x"]);
    }
    #[test]
    fn keys_gone_from_both_sides_are_dropped_and_first_update_records() {
        assert!(
            run(
                Mode::TwoWay,
                &[],
                &[],
                Some(&state_of(&[("a", 1, 100)])),
                &Selection::default(),
                |_| OpOutcome::Done
            )
            .entries
            .is_empty()
        );
        assert_eq!(
            keys_of(&run(
                Mode::Update,
                &[("a", 1, 100)],
                &[],
                None,
                &Selection::default(),
                |_| OpOutcome::Done
            )),
            ["a"]
        );
    }
    #[test]
    fn blocked_keys_keep_old_entries_inside_them() {
        let st = state_of(&[("d/x", 1, 100), ("gone", 1, 100)]);
        let c = compare(
            Mode::TwoWay,
            blocked(
                tree(&[]),
                "d",
                crate::scan::BlockReason::Unreadable {
                    detail: String::new(),
                },
            ),
            tree(&[]),
            Some(&st),
        );
        let sel = Selection::default();
        let p = build_plan(&c, &sel, &labels());
        let next = next_state(Some(&st), &c, &sel, &p, &report(&p, |_| OpOutcome::Done));
        assert_eq!(keys_of(&next), ["d", "d/x"]);
    }
    #[test]
    fn the_next_state_records_the_mode_that_wrote_it() {
        for mode in [Mode::Update, Mode::TwoWay] {
            let next = run(
                mode,
                &[("a", 1, 100)],
                &[],
                None,
                &Selection::default(),
                |_| OpOutcome::Done,
            );
            assert_eq!(next.written_by, mode);
        }
    }
    #[test]
    fn two_way_keeps_nothing_of_state_written_by_update() {
        // Ruling R18. Update recorded `a` and `d/x`, then `a` was deleted on
        // the right. Two-way copies `a` back, and the copy fails; with `d`
        // left out, `d/x` is not compared at all. Keeping the Update entries
        // would make the next Two-way remove `a` from the left.
        let mut st = state_of(&[("a", 1, 100), ("d/x", 1, 100)]);
        st.written_by = Mode::Update;
        let mut sel = Selection::default();
        sel.left_out.insert(key("d"));
        let next = run(
            Mode::TwoWay,
            &[("a", 1, 100), ("d/x", 1, 100)],
            &[("d/x", 1, 100)],
            Some(&st),
            &sel,
            skipped,
        );
        assert_eq!(next.written_by, Mode::TwoWay);
        assert!(next.entries.is_empty(), "{:?}", keys_of(&next));
        let again = compare(Mode::TwoWay, tree(&[("a", 1, 100)]), tree(&[]), Some(&next));
        assert_eq!(
            act(&again, "a"),
            (Action::Copy(crate::compare::Way::ToRight), None)
        );
    }
    #[test]
    fn store_keeps_the_writer_and_ignores_files_of_the_old_format() {
        #[derive(Serialize)]
        struct OldFormat {
            entries: BTreeMap<Key, StateEntry>,
        }
        let d = tempfile::tempdir().unwrap();
        let store = StateStore::new(d.path());
        let pair = PairKey::new("vol:1/x", "vol:2/y");
        let mut st = state_of(&[("a", 1, 100)]);
        st.written_by = Mode::Update;
        store.save(&pair, &st).unwrap();
        assert_eq!(store.load(&pair).unwrap().written_by, Mode::Update);
        // A file written before `written_by` existed is no state at all.
        let old = OldFormat {
            entries: st.entries.clone(),
        };
        let mut bytes = b"FSS1".to_vec();
        bytes.extend(postcard::to_stdvec(&old).unwrap());
        std::fs::write(
            d.path().join("pairs").join(format!("{}.state", pair.id)),
            bytes,
        )
        .unwrap();
        assert!(store.load(&pair).is_none());
    }
    #[test]
    fn store_round_trips_swaps_and_survives_garbage() {
        let d = tempfile::tempdir().unwrap();
        let store = StateStore::new(d.path());
        let mut st = PairState::new(Mode::TwoWay);
        st.entries.insert(
            key("a"),
            StateEntry {
                path: RelPath::new("a"),
                kind: Kind::File,
                left: m(1, 100),
                right: m(2, 200),
            },
        );
        store
            .save(&PairKey::new("vol:1/x", "vol:2/y"), &st)
            .unwrap();
        assert_eq!(
            store
                .load(&PairKey::new("vol:1/x", "vol:2/y"))
                .unwrap()
                .entries[&key("a")]
                .right,
            m(2, 200)
        );
        let swapped = store.load(&PairKey::new("vol:2/y", "vol:1/x")).unwrap();
        assert_eq!(
            (
                swapped.entries[&key("a")].left,
                swapped.entries[&key("a")].right
            ),
            (m(2, 200), m(1, 100))
        );
        let file = d
            .path()
            .join("pairs")
            .join(format!("{}.state", PairKey::new("vol:1/x", "vol:2/y").id));
        std::fs::write(&file, b"garbage").unwrap();
        assert!(store.load(&PairKey::new("vol:1/x", "vol:2/y")).is_none());
        assert!(store.load(&PairKey::new("vol:9/a", "vol:9/b")).is_none());
    }
    #[test]
    fn saving_through_a_swapped_key_stores_the_same_pair() {
        let d = tempfile::tempdir().unwrap();
        let store = StateStore::new(d.path());
        let mut st = PairState::new(Mode::TwoWay);
        st.entries.insert(
            key("a"),
            StateEntry {
                path: RelPath::new("a"),
                kind: Kind::File,
                left: m(1, 100),
                right: m(2, 200),
            },
        );
        store
            .save(&PairKey::new("vol:2/y", "vol:1/x"), &st)
            .unwrap();
        let back = store.load(&PairKey::new("vol:2/y", "vol:1/x")).unwrap();
        assert_eq!(back, st);
        let other = store.load(&PairKey::new("vol:1/x", "vol:2/y")).unwrap();
        assert_eq!(other.entries[&key("a")].left, m(2, 200));
        store
            .save(
                &PairKey::new("vol:2/y", "vol:1/x"),
                &PairState::new(Mode::TwoWay),
            )
            .unwrap();
    }
}
