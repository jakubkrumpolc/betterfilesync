//! Recognises files that were moved or renamed on one side, so the other
//! side can rename its own copy instead of getting the file again.
//!
//! Size and time can match by chance, so a pair is only a proposal: the
//! executor compares the contents before it moves anything.

use crate::compare::{Action, Comparison, Item, Note, Way};
use crate::model::{Kind, Meta, Mode, Side};
use crate::paths::Key;
use crate::selection::present;
use crate::state::PairState;
use std::collections::{BTreeSet, HashMap};

/// How many equally good places a file is looked for in. It keeps thousands
/// of files with one name and size from being compared with each other.
const LOOK_AT_MOST: usize = 64;

/// A file on one side only.
struct Lone {
    key: Key,
    meta: Meta,
}

impl Lone {
    /// Folded, as it comes from the key.
    fn name(&self) -> &str {
        self.key.as_str().rsplit('/').next().unwrap_or_default()
    }

    fn extension(&self) -> Option<&str> {
        self.name().rsplit_once('.').map(|(_, e)| e)
    }
}

/// Sets [`Item::moved`] on both halves of each pair: a file the mode would
/// copy, and the same file under another path on the side it goes to.
///
/// Mirror and Two-way pair it with a file they would remove. Update removes
/// nothing, so there the stored state must show that the other file was in
/// sync after the last run: then it is gone from the left because it was
/// moved or deleted there. A state that can't tell that ([`PairState::exact`])
/// finds no moves. A folder this empties is removed, as it is on the left.
pub fn pair_moves(cmp: &mut Comparison, state: Option<&PairState>) {
    let ways: &[Way] = match cmp.mode {
        Mode::Mirror | Mode::Update => &[Way::ToRight],
        Mode::TwoWay => &[Way::ToRight, Way::ToLeft],
    };
    let state = state.filter(|s| s.usable_by(cmp.mode) && s.exact);
    for &way in ways {
        let old = lone_files(cmp, |key, item| is_old(cmp.mode, key, item, way, state));
        if old.is_empty() {
            continue;
        }
        let new = lone_files(cmp, |_, item| {
            (item.action == Action::Copy(way) && item.note.is_none())
                .then(|| present(item, way.source()))
                .flatten()
                .filter(|p| p.kind == Kind::File && present(item, way.target()).is_none())
                .map(|p| p.meta)
        });
        for (n, o) in pairs(&new, &old) {
            let (n, o) = (&new[n].key, &old[o].key);
            for (key, partner) in [(n, o), (o, n)] {
                if let Some(item) = cmp.items.get_mut(key) {
                    item.moved = Some(Box::new(partner.clone()));
                }
            }
        }
    }
    if cmp.mode == Mode::Update
        && let Some(state) = state
    {
        remove_emptied_folders(cmp, state);
    }
}

fn lone_files(cmp: &Comparison, wanted: impl Fn(&Key, &Item) -> Option<Meta>) -> Vec<Lone> {
    cmp.items
        .iter()
        .filter_map(|(key, item)| {
            let meta = wanted(key, item)?;
            Some(Lone {
                key: key.clone(),
                meta,
            })
        })
        .collect()
}

/// The meta of a file that `way`'s target has and may be moved away.
fn is_old(mode: Mode, key: &Key, item: &Item, way: Way, state: Option<&PairState>) -> Option<Meta> {
    let target = way.target();
    let p = present(item, target).filter(|p| p.kind == Kind::File)?;
    if present(item, way.source()).is_some() || item.note.is_some() {
        return None;
    }
    let goes = match mode {
        Mode::Mirror | Mode::TwoWay => item.action == Action::Remove(target),
        // Changed since: it is no longer what the left had.
        Mode::Update => state
            .and_then(|s| s.entries.get(key))
            .is_some_and(|e| e.kind == Kind::File && e.right.same_content(&p.meta)),
    };
    goes.then_some(p.meta)
}

/// How many folder names, from the file up, two paths have in common.
fn shared_folders(a: &Key, b: &Key) -> usize {
    let (a, b) = (a.as_str().rsplit('/'), b.as_str().rsplit('/'));
    a.zip(b).skip(1).take_while(|(x, y)| x == y).count()
}

/// Pairs of indices into `new` and `old`. The same name counts most, then the
/// most alike path. A file with another name only counts when nothing else
/// on either side could be it.
fn pairs(new: &[Lone], old: &[Lone]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut by_name: HashMap<(u64, &str), Vec<usize>> = HashMap::new();
    for (i, o) in old.iter().enumerate() {
        by_name.entry((o.meta.size, o.name())).or_default().push(i);
    }
    let mut old_left = vec![true; old.len()];
    let mut new_left = Vec::new();
    for (n, file) in new.iter().enumerate() {
        let here = by_name.get_mut(&(file.meta.size, file.name()));
        let best = here.and_then(|places| {
            let at = places
                .iter()
                .enumerate()
                .take(LOOK_AT_MOST)
                .filter(|&(_, &o)| old[o].meta.same_content(&file.meta))
                // `rev`, so that the first of several equal ones wins.
                .rev()
                .max_by_key(|&(_, &o)| shared_folders(&file.key, &old[o].key))
                .map(|(at, _)| at)?;
            Some(places.remove(at))
        });
        match best {
            Some(o) => {
                old_left[o] = false;
                found.push((n, o));
            }
            None => new_left.push(n),
        }
    }

    // An empty file is as quick to make as to move.
    let mut by_size: HashMap<u64, (Vec<usize>, Vec<usize>)> = HashMap::new();
    for &n in new_left.iter().filter(|&&n| new[n].meta.size > 0) {
        by_size.entry(new[n].meta.size).or_default().0.push(n);
    }
    for (o, file) in old.iter().enumerate().filter(|&(o, _)| old_left[o]) {
        if let Some(group) = by_size.get_mut(&file.meta.size) {
            group.1.push(o);
        }
    }
    for (news, olds) in by_size.into_values() {
        if news.len() > LOOK_AT_MOST || olds.len() > LOOK_AT_MOST {
            continue;
        }
        let fits = |n: usize, o: usize| new[n].meta.same_content(&old[o].meta);
        for &n in &news {
            let mut candidates = olds.iter().copied().filter(|&o| fits(n, o));
            if let (Some(o), None) = (candidates.next(), candidates.next())
                && news.iter().filter(|&&other| fits(other, o)).count() == 1
                && new[n].extension() == old[o].extension()
            {
                found.push((n, o));
            }
        }
    }
    found
}

/// Update: a folder on the right that was in sync, is gone from the left, and
/// holds nothing but files that were moved away and folders like itself.
fn remove_emptied_folders(cmp: &mut Comparison, state: &PairState) {
    let lone_folder = |key: &Key, item: &Item| {
        item.left.is_none()
            && item.note.is_none()
            && item.right.is_some_and(|p| p.kind == Kind::Dir)
            && state.entries.get(key).is_some_and(|e| e.kind == Kind::Dir)
            && !cmp.holds_excluded.right.contains(key)
    };
    let mut emptied: BTreeSet<Key> = BTreeSet::new();
    let mut stays: BTreeSet<Key> = BTreeSet::new();
    for (key, item) in cmp.items.iter().filter(|(_, item)| item.left.is_none()) {
        let blocked = matches!(item.note, Some(Note::Blocked(_)));
        if item.moved.is_some() {
            emptied.extend(key.ancestors());
        } else if blocked || (item.right.is_some() && !lone_folder(key, item)) {
            stays.extend(key.ancestors());
        }
    }
    if emptied.is_empty() {
        return;
    }
    // A folder comes before what is in it, so `inside` is known by then.
    let mut inside: Option<Key> = None;
    let mut goes = Vec::new();
    for (key, item) in &cmp.items {
        if inside.as_ref().is_some_and(|top| !key.is_within(top)) {
            inside = None;
        }
        if lone_folder(key, item)
            && !stays.contains(key)
            && (inside.is_some() || emptied.contains(key))
        {
            goes.push(key.clone());
            inside.get_or_insert_with(|| key.clone());
        }
    }
    for key in goes {
        if let Some(item) = cmp.items.get_mut(&key) {
            item.action = Action::Remove(Side::Right);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::compare;
    use crate::plan::{PlanOptions, build_plan};
    use crate::selection::Selection;
    use crate::summary::summarize;
    use crate::testutil::*;

    fn paired(
        mode: Mode,
        l: &[(&str, u64, i64)],
        r: &[(&str, u64, i64)],
        s: Option<&PairState>,
    ) -> Comparison {
        let mut c = compare(mode, tree(l), tree(r), s);
        pair_moves(&mut c, s);
        c
    }

    fn lines(c: &Comparison, sel: &Selection) -> Vec<String> {
        let opts = PlanOptions {
            labels: crate::model::PerSide::new("This PC".into(), "T7".into()),
        };
        let p = build_plan(c, sel, &opts);
        p.ops.iter().map(|o| o.kind.to_string()).collect()
    }

    fn plan(c: &Comparison) -> Vec<String> {
        lines(c, &Selection::default())
    }

    #[test]
    fn mirror_moves_a_renamed_folder_and_removes_the_old_one() {
        let c = paired(
            Mode::Mirror,
            &[("Trip 2026/a.jpg", 5, 100), ("Trip 2026/day/b.jpg", 6, 100)],
            &[("Trip/a.jpg", 5, 100), ("Trip/day/b.jpg", 6, 100)],
            None,
        );
        assert_eq!(
            plan(&c),
            [
                "move R Trip/a.jpg -> Trip 2026/a.jpg",
                "move R Trip/day/b.jpg -> Trip 2026/day/b.jpg",
                "remove R Trip/day/",
                "remove R Trip/",
                "mkdir R Trip 2026",
                "mkdir R Trip 2026/day",
            ]
        );
        let s = summarize(&c, &Selection::default());
        assert_eq!((s.totals.moved.files, s.totals.moved.bytes), (2, 11));
        assert_eq!((s.totals.new.files, s.totals.remove.files), (0, 0));
        assert_eq!((s.write_bytes.right, s.remove_files.right), (0, 0));
    }

    #[test]
    fn a_file_with_another_time_or_size_is_not_a_move() {
        let c = paired(
            Mode::Mirror,
            &[("new/a", 5, 100), ("new/b", 5, 100)],
            &[("old/a", 5, 103), ("old/b", 6, 100)],
            None,
        );
        assert!(c.items.values().all(|i| i.moved.is_none()));
    }

    #[test]
    fn two_seconds_apart_is_the_same_file_as_in_a_compare() {
        let c = paired(Mode::Mirror, &[("n/a", 5, 100)], &[("o/a", 5, 102)], None);
        assert_eq!(c.items[&key("n/a")].moved.as_deref(), Some(&key("o/a")));
        assert_eq!(c.items[&key("o/a")].moved.as_deref(), Some(&key("n/a")));
    }

    #[test]
    fn the_most_alike_path_wins_when_names_repeat() {
        let c = paired(
            Mode::Mirror,
            &[("new/x/cover.jpg", 5, 100), ("new/y/cover.jpg", 5, 100)],
            &[("old/y/cover.jpg", 5, 100), ("old/x/cover.jpg", 5, 100)],
            None,
        );
        for d in ["x", "y"] {
            assert_eq!(
                c.items[&key(&format!("new/{d}/cover.jpg"))]
                    .moved
                    .as_deref(),
                Some(&key(&format!("old/{d}/cover.jpg")))
            );
        }
    }

    #[test]
    fn another_name_counts_only_when_nothing_else_fits() {
        let c = paired(
            Mode::Mirror,
            &[("b.jpg", 5, 100)],
            &[("a.jpg", 5, 100)],
            None,
        );
        assert_eq!(plan(&c), ["move R a.jpg -> b.jpg"]);
        // Two could be it.
        let two = &[("a.jpg", 5, 100), ("c.jpg", 5, 100)];
        let c = paired(Mode::Mirror, &[("b.jpg", 5, 100)], two, None);
        assert!(c.items.values().all(|i| i.moved.is_none()));
        let c = paired(Mode::Mirror, two, &[("b.jpg", 5, 100)], None);
        assert!(c.items.values().all(|i| i.moved.is_none()));
        // Another kind of file, and an empty one.
        let c = paired(
            Mode::Mirror,
            &[("b.txt", 5, 100)],
            &[("a.jpg", 5, 100)],
            None,
        );
        assert!(c.items.values().all(|i| i.moved.is_none()));
        let c = paired(
            Mode::Mirror,
            &[("b.jpg", 0, 100)],
            &[("a.jpg", 0, 100)],
            None,
        );
        assert!(c.items.values().all(|i| i.moved.is_none()));
    }

    #[test]
    fn leaving_out_either_half_undoes_the_pair() {
        let c = paired(
            Mode::Mirror,
            &[("new/a", 5, 100)],
            &[("old/a", 5, 100)],
            None,
        );
        let out = |k: &str| {
            let mut sel = Selection::default();
            sel.left_out.insert(key(k));
            sel
        };
        assert_eq!(
            lines(&c, &out("new")),
            ["remove R old/a", "remove R old/"],
            "the new one is left out"
        );
        assert_eq!(
            lines(&c, &out("old")),
            ["mkdir R new", "copy L->R new/a"],
            "the old one is left out"
        );
    }

    #[test]
    fn two_way_moves_on_the_side_that_still_has_the_old_name() {
        let s = state_of(&[("d/", 0, 0), ("d/a", 5, 100)]);
        let old: &[(&str, u64, i64)] = &[("d/a", 5, 100)];
        let new: &[(&str, u64, i64)] = &[("e/a", 5, 100)];
        let c = paired(Mode::TwoWay, new, old, Some(&s));
        assert_eq!(plan(&c), ["move R d/a -> e/a", "remove R d/", "mkdir R e"]);
        let c = paired(Mode::TwoWay, old, new, Some(&s));
        assert_eq!(plan(&c), ["move L d/a -> e/a", "remove L d/", "mkdir L e"]);
        // Without a state nothing is removed, so nothing is moved.
        let c = paired(Mode::TwoWay, new, old, None);
        assert!(c.items.values().all(|i| i.moved.is_none()));
    }

    #[test]
    fn update_moves_only_what_was_in_sync_before() {
        let l: &[(&str, u64, i64)] = &[("e/a", 5, 100)];
        let r: &[(&str, u64, i64)] = &[("d/a", 5, 100)];
        let c = paired(Mode::Update, l, r, None);
        assert_eq!(plan(&c), ["mkdir R e", "copy L->R e/a"]);
        // It was on the right only, so it is nothing of the left's.
        let s = state_of(&[("other", 5, 100)]);
        let c = paired(Mode::Update, l, r, Some(&s));
        assert_eq!(plan(&c), ["mkdir R e", "copy L->R e/a"]);
        let s = state_of(&[("d/a", 5, 100)]);
        let c = paired(Mode::Update, l, r, Some(&s));
        assert_eq!(plan(&c), ["move R d/a -> e/a", "remove R d/", "mkdir R e"]);
    }

    #[test]
    fn update_keeps_a_folder_that_still_holds_something() {
        let s = state_of(&[("d/a", 5, 100), ("d/gone", 7, 100), ("d/sub/", 0, 0)]);
        let l: &[(&str, u64, i64)] = &[("e/a", 5, 100)];
        // "gone" was deleted on the left; Update leaves it on the right.
        let r: &[(&str, u64, i64)] = &[("d/a", 5, 100), ("d/gone", 7, 100), ("d/sub/", 0, 0)];
        let c = paired(Mode::Update, l, r, Some(&s));
        assert_eq!(plan(&c), ["move R d/a -> e/a", "mkdir R e"]);
        // Empty folders in a folder that goes, go with it.
        let r: &[(&str, u64, i64)] = &[("d/a", 5, 100), ("d/sub/", 0, 0)];
        let c = paired(Mode::Update, l, r, Some(&s));
        assert_eq!(
            plan(&c),
            [
                "move R d/a -> e/a",
                "remove R d/sub/",
                "remove R d/",
                "mkdir R e"
            ]
        );
        // One that was never in sync is the right's own.
        let r: &[(&str, u64, i64)] = &[("d/a", 5, 100), ("d/mine/", 0, 0)];
        let c = paired(Mode::Update, l, r, Some(&s));
        assert_eq!(plan(&c), ["move R d/a -> e/a", "mkdir R e"]);
    }

    #[test]
    fn update_keeps_the_old_folder_when_the_new_one_is_left_out() {
        let s = state_of(&[("d/a", 5, 100)]);
        let c = paired(
            Mode::Update,
            &[("e/a", 5, 100)],
            &[("d/a", 5, 100)],
            Some(&s),
        );
        let mut sel = Selection::default();
        sel.left_out.insert(key("e"));
        assert!(lines(&c, &sel).is_empty());
    }

    #[test]
    fn many_files_with_one_name_and_size_stay_quick() {
        let spec = |top: &str| -> Vec<(String, u64, i64)> {
            (0..30_000)
                .map(|i| (format!("{top}/{i:05}/index.html"), 10, 100))
                .collect()
        };
        let mut c = compare(
            Mode::Mirror,
            tree_owned(&spec("new")),
            tree_owned(&spec("old")),
            None,
        );
        let t = std::time::Instant::now();
        pair_moves(&mut c, None);
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
        let moved = c.items.values().filter(|i| i.moved.is_some()).count();
        assert_eq!(moved, 60_000);
        assert_eq!(
            c.items[&key("new/29999/index.html")].moved.as_deref(),
            Some(&key("old/29999/index.html"))
        );
    }

    #[test]
    fn folded_names_match() {
        let c = paired(
            Mode::Mirror,
            &[("n/A.JPG", 5, 100)],
            &[("o/a.jpg", 5, 100)],
            None,
        );
        assert_eq!(
            plan(&c),
            ["move R o/a.jpg -> n/A.JPG"]
                .into_iter()
                .chain(["remove R o/", "mkdir R n"])
                .collect::<Vec<_>>()
        );
    }
}
