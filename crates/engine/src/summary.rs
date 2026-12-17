//! Totals, warnings, folder rows and the file-list query behind the Review screen.

use crate::compare::{Action, Comparison, Item, Note, Way};
use crate::model::{Kind, Meta, PerSide, Side};
use crate::paths::{Key, RelPath, fold};
use crate::scan::Blocked;
use crate::selection::{Selection, is_file_on, item_is_file, present, subtree};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How many example paths a warning carries.
pub const FIRST_FEW: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Category {
    Same,
    New,
    Changed,
    ReplacesNewer,
    Remove,
    Conflict,
    DeletedOnRight,
    /// Differs, but the mode leaves it as it is.
    LeftAlone,
    Skipped,
}

/// The review category of `item`. Ignores `left_out`. A conflict stays a
/// conflict even when resolved.
pub fn category(item: &Item, sel: &Selection) -> Category {
    match &item.note {
        Some(Note::Blocked(_)) => return Category::Skipped,
        Some(Note::Conflict(_)) => return Category::Conflict,
        Some(Note::DeletedOnRight) => {
            return if sel.is_opted_in(&item.path.key()) {
                Category::New
            } else {
                Category::DeletedOnRight
            };
        }
        Some(Note::KindMismatch | Note::NewerOnRight) => return Category::LeftAlone,
        Some(Note::ReplacesNewer) | None => {}
    }
    match item.action {
        Action::Copy(_) => Category::New,
        Action::Replace(_) if item.note == Some(Note::ReplacesNewer) => Category::ReplacesNewer,
        Action::Replace(_) | Action::RenameCase(_) | Action::KeepBoth => Category::Changed,
        Action::Remove(_) => Category::Remove,
        Action::Nothing if item.left.is_some() && item.right.is_some() => Category::Same,
        Action::Nothing => Category::LeftAlone,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub files: u64,
    pub bytes: u64,
}

impl Count {
    fn add(&mut self, bytes: u64) {
        self.files += 1;
        self.bytes += bytes;
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub new: Count,
    pub changed: Count,
    pub remove: Count,
    pub same: Count,
    /// Unresolved conflicts only.
    pub conflicts: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Warning {
    Removes {
        side: Side,
        count: u64,
        first: Vec<RelPath>,
    },
    ReplacesNewer {
        count: u64,
        first: Vec<RelPath>,
    },
    Conflicts {
        count: u64,
        first: Vec<RelPath>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub totals: Totals,
    /// Bytes to write into each side.
    pub write_bytes: PerSide<u64>,
    /// Files to remove from each side.
    pub remove_files: PerSide<u64>,
    /// Files on each side.
    pub side_files: PerSide<u64>,
    pub warnings: Vec<Warning>,
    pub deleted_on_right: u64,
    pub skipped: Vec<Blocked>,
}

/// A count plus the first few paths, for a warning.
#[derive(Default)]
struct Tally {
    count: u64,
    first: Vec<RelPath>,
}

impl Tally {
    fn add(&mut self, path: &RelPath) {
        self.count += 1;
        if self.first.len() < FIRST_FEW {
            self.first.push(path.clone());
        }
    }
}

fn size_on(item: &Item, side: Side) -> u64 {
    present(item, side)
        .filter(|p| p.kind == Kind::File)
        .map_or(0, |p| p.meta.size)
}

/// Bytes read from the source side of a copy or replace.
fn source_size(item: &Item, way: Way) -> u64 {
    size_on(item, way.source())
}

/// Bytes an action moves or removes.
fn action_bytes(item: &Item, action: Action) -> u64 {
    match action {
        Action::Copy(w) | Action::Replace(w) => source_size(item, w),
        Action::KeepBoth => size_on(item, Side::Left) + size_on(item, Side::Right),
        Action::Remove(side) => size_on(item, side),
        Action::Nothing | Action::RenameCase(_) => 0,
    }
}

pub fn summarize(cmp: &Comparison, sel: &Selection) -> Summary {
    let mut totals = Totals::default();
    let mut write_bytes = PerSide::<u64>::default();
    let mut remove_files = PerSide::<u64>::default();
    let mut side_files = PerSide::<u64>::default();
    let (mut removes, mut newer, mut conflicts) = (
        PerSide::<Tally>::default(),
        Tally::default(),
        Tally::default(),
    );
    let mut deleted_on_right = 0;
    let mut skipped = Vec::new();
    // The outermost blocked item so far; keys inside it are not listed again.
    let mut skipped_root: Option<&Key> = None;

    for (key, item) in &cmp.items {
        if let Some(Note::Blocked(reason)) = &item.note
            && !skipped_root.is_some_and(|root| key.is_within(root))
        {
            skipped_root = Some(key);
            skipped.push(Blocked {
                path: item.path.clone(),
                reason: reason.clone(),
            });
        }
        if !item_is_file(item) {
            continue;
        }
        for side in [Side::Left, Side::Right] {
            if is_file_on(item, side) {
                *side_files.get_mut(side) += 1;
            }
        }
        if sel.is_left_out(key) {
            continue;
        }
        let action = sel.effective_action(item);
        match action {
            Action::Copy(w) | Action::Replace(w) => {
                *write_bytes.get_mut(w.target()) += source_size(item, w);
            }
            Action::KeepBoth => {
                write_bytes.left += size_on(item, Side::Right);
                write_bytes.right += size_on(item, Side::Left);
            }
            Action::Remove(side) => {
                *remove_files.get_mut(side) += 1;
                removes.get_mut(side).add(&item.path);
            }
            Action::Nothing | Action::RenameCase(_) => {}
        }
        let cat = category(item, sel);
        let bytes = action_bytes(item, action);
        match cat {
            Category::Same => {
                let side = if item.left.is_some() {
                    Side::Left
                } else {
                    Side::Right
                };
                totals.same.add(size_on(item, side));
            }
            Category::New => totals.new.add(bytes),
            Category::Changed => totals.changed.add(bytes),
            Category::ReplacesNewer => {
                totals.changed.add(bytes);
                newer.add(&item.path);
            }
            Category::Remove => totals.remove.add(bytes),
            Category::Conflict if sel.resolution_for(item).is_some() => match action {
                Action::Nothing => {}
                Action::Remove(_) => totals.remove.add(bytes),
                _ => totals.changed.add(bytes),
            },
            Category::Conflict => {
                totals.conflicts += 1;
                conflicts.add(&item.path);
            }
            Category::DeletedOnRight => deleted_on_right += 1,
            Category::LeftAlone | Category::Skipped => {}
        }
    }

    let mut warnings = Vec::new();
    for side in [Side::Left, Side::Right] {
        let t = std::mem::take(removes.get_mut(side));
        if t.count > 0 {
            warnings.push(Warning::Removes {
                side,
                count: t.count,
                first: t.first,
            });
        }
    }
    if newer.count > 0 {
        warnings.push(Warning::ReplacesNewer {
            count: newer.count,
            first: newer.first,
        });
    }
    if conflicts.count > 0 {
        warnings.push(Warning::Conflicts {
            count: conflicts.count,
            first: conflicts.first,
        });
    }
    Summary {
        totals,
        write_bytes,
        remove_files,
        side_files,
        warnings,
        deleted_on_right,
        skipped,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRow {
    pub path: RelPath,
    /// `path`'s key, to put in [`Selection::left_out`] as it is. For the
    /// loose-files row it is the parent folder's key; leave those files out
    /// with [`Selection::set_loose_files`].
    pub key: Key,
    /// The row for the files sitting directly in `path`.
    pub loose_files: bool,
    pub new: u64,
    pub changed: u64,
    pub remove: u64,
    pub conflicts: u64,
    pub transfer_bytes: u64,
    pub has_subfolders: bool,
    pub left_out: bool,
}

impl FolderRow {
    fn new(path: RelPath, loose_files: bool) -> FolderRow {
        FolderRow {
            key: path.key(),
            path,
            loose_files,
            new: 0,
            changed: 0,
            remove: 0,
            conflicts: 0,
            transfer_bytes: 0,
            has_subfolders: false,
            left_out: false,
        }
    }

    /// Adds one file's `item.action` (not the selection's) to the counts.
    fn add_file(&mut self, item: &Item) {
        match item.action {
            Action::Copy(w) => {
                self.new += 1;
                self.transfer_bytes += source_size(item, w);
            }
            Action::Replace(w) => {
                self.changed += 1;
                self.transfer_bytes += source_size(item, w);
            }
            Action::RenameCase(_) | Action::KeepBoth => self.changed += 1,
            Action::Remove(_) => self.remove += 1,
            Action::Nothing => {}
        }
        if matches!(item.note, Some(Note::Conflict(_))) {
            self.conflicts += 1;
        }
    }
}

/// The child folders of `parent` in key order, then one row for the files
/// directly inside `parent` (when there are any).
pub fn folder_rows(cmp: &Comparison, sel: &Selection, parent: &RelPath) -> Vec<FolderRow> {
    let parent_key = parent.key();
    let child_depth = parent.depth() + 1;
    let mut children: BTreeMap<Key, FolderRow> = BTreeMap::new();
    let mut loose = FolderRow::new(parent.clone(), true);
    let (mut loose_count, mut loose_left_out) = (0u64, 0u64);

    for (key, item) in subtree(cmp, &parent_key) {
        if *key == parent_key {
            continue;
        }
        let depth = item.path.depth();
        if depth == child_depth && item_is_file(item) {
            loose.add_file(item);
            loose_count += 1;
            loose_left_out += u64::from(sel.is_left_out(key));
            continue;
        }
        // The child folder this item belongs to (or is).
        let child_path = RelPath::new(
            &item
                .path
                .as_str()
                .split('/')
                .take(child_depth)
                .collect::<Vec<_>>()
                .join("/"),
        );
        let child_key = child_path.key();
        let row = children
            .entry(child_key.clone())
            .or_insert_with(|| FolderRow::new(child_path, false));
        if depth > child_depth {
            // A folder below the child, or any file deeper than the child's own files.
            row.has_subfolders |= !item_is_file(item) || depth > child_depth + 1;
        }
        if item_is_file(item) {
            row.add_file(item);
        }
    }

    let mut rows: Vec<FolderRow> = children
        .into_iter()
        .map(|(key, mut row)| {
            row.left_out = sel.is_left_out(&key);
            row
        })
        .collect();
    if loose_count > 0 {
        loose.left_out = sel.is_left_out(&parent_key) || loose_left_out == loose_count;
        rows.push(loose);
    }
    rows
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemQuery {
    /// Empty means everything except `Same`.
    pub categories: Vec<Category>,
    /// Case-insensitive substring of the path.
    pub search: String,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRow {
    pub path: RelPath,
    /// The item's key, for [`Selection`]'s sets as it is.
    pub key: Key,
    pub kind: Kind,
    pub category: Category,
    /// What will run once the selection is applied.
    pub action: Action,
    pub note: Option<Note>,
    /// False when left out, or deleted on the right and not opted in.
    pub included: bool,
    pub left: Option<Meta>,
    pub right: Option<Meta>,
}

/// One page of matching items, and the total number of matches.
pub fn query_items(cmp: &Comparison, sel: &Selection, q: &ItemQuery) -> (Vec<ItemRow>, usize) {
    let needle = fold(&q.search);
    let mut total = 0;
    let mut page = Vec::new();
    for (key, item) in &cmp.items {
        let cat = category(item, sel);
        let wanted = if q.categories.is_empty() {
            cat != Category::Same
        } else {
            q.categories.contains(&cat)
        };
        if !wanted || !(needle.is_empty() || key.as_str().contains(&needle)) {
            continue;
        }
        if total >= q.offset && page.len() < q.limit {
            page.push(ItemRow {
                path: item.path.clone(),
                key: key.clone(),
                kind: item.left.or(item.right).map_or(Kind::Dir, |p| p.kind),
                category: cat,
                action: sel.effective_action(item),
                note: item.note.clone(),
                included: !sel.is_left_out(key) && cat != Category::DeletedOnRight,
                left: item.left.map(|p| p.meta),
                right: item.right.map(|p| p.meta),
            });
        }
        total += 1;
    }
    (page, total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::compare;
    use crate::model::{Mode, Side};
    use crate::paths::RelPath;
    use crate::selection::Selection;
    use crate::testutil::*;

    fn base() -> Comparison {
        compare(
            Mode::Mirror,
            tree(&[
                ("new.txt", 10, 100),
                ("chg.txt", 20, 200),
                ("same.txt", 5, 100),
            ]),
            tree(&[
                ("chg.txt", 15, 100),
                ("same.txt", 5, 100),
                ("old.txt", 7, 100),
            ]),
            None,
        )
    }

    #[test]
    fn totals_count_files_and_bytes() {
        let s = summarize(&base(), &Selection::default());
        assert_eq!(
            s.totals.new,
            Count {
                files: 1,
                bytes: 10
            }
        );
        assert_eq!(
            s.totals.changed,
            Count {
                files: 1,
                bytes: 20
            }
        );
        assert_eq!(s.totals.remove, Count { files: 1, bytes: 7 });
        assert_eq!(s.totals.same, Count { files: 1, bytes: 5 });
        assert_eq!(
            (
                s.write_bytes.right,
                s.remove_files.right,
                s.side_files.left,
                s.side_files.right
            ),
            (30, 1, 3, 3)
        );
    }

    #[test]
    fn leaving_out_a_folder_removes_it_from_totals() {
        let c = compare(
            Mode::Mirror,
            tree(&[("a/1", 10, 100), ("b/1", 10, 100)]),
            tree(&[]),
            None,
        );
        let mut sel = Selection::default();
        sel.left_out.insert(key("A"));
        let s = summarize(&c, &sel);
        assert_eq!((s.totals.new.files, s.write_bytes.right), (1, 10));
    }

    #[test]
    fn removal_warning_names_the_first_three() {
        let c = compare(
            Mode::Mirror,
            tree(&[("k", 1, 1)]),
            tree(&[
                ("k", 1, 1),
                ("r1", 1, 1),
                ("r2", 1, 1),
                ("r3", 1, 1),
                ("r4", 1, 1),
                ("r5", 1, 1),
            ]),
            None,
        );
        assert_eq!(
            summarize(&c, &Selection::default()).warnings,
            [Warning::Removes {
                side: Side::Right,
                count: 5,
                first: vec![RelPath::new("r1"), RelPath::new("r2"), RelPath::new("r3")]
            }]
        );
    }

    #[test]
    fn replacing_a_newer_file_warns_and_counts_as_changed() {
        let c = compare(
            Mode::Mirror,
            tree(&[("a", 1, 100)]),
            tree(&[("a", 2, 200)]),
            None,
        );
        let s = summarize(&c, &Selection::default());
        assert_eq!(
            s.warnings,
            [Warning::ReplacesNewer {
                count: 1,
                first: vec![RelPath::new("a")]
            }]
        );
        assert_eq!(s.totals.changed.files, 1);
    }

    #[test]
    fn conflicts_warn_and_count() {
        let c = compare(
            Mode::TwoWay,
            tree(&[("a", 1, 100)]),
            tree(&[("a", 2, 200)]),
            None,
        );
        let s = summarize(&c, &Selection::default());
        assert_eq!(s.totals.conflicts, 1);
        assert_eq!(
            s.warnings,
            [Warning::Conflicts {
                count: 1,
                first: vec![RelPath::new("a")]
            }]
        );
        // Resolving it moves it from conflicts to changed and silences the warning.
        let mut sel = Selection::default();
        sel.resolutions
            .insert(key("a"), crate::selection::Resolution::KeepLeft);
        let s = summarize(&c, &sel);
        assert_eq!(
            (s.totals.conflicts, s.totals.changed.files, s.warnings.len()),
            (0, 1, 0)
        );
        assert_eq!(category(&c.items[&key("a")], &sel), Category::Conflict);
    }

    #[test]
    fn deleted_on_right_is_counted_until_opted_in() {
        let c = compare(
            Mode::Update,
            tree(&[("a", 1, 100)]),
            tree(&[]),
            Some(&state_of(&[("a", 1, 100)])),
        );
        let mut sel = Selection::default();
        let s = summarize(&c, &sel);
        assert_eq!((s.deleted_on_right, s.totals.new.files), (1, 0));
        sel.opted_in.insert(key("a"));
        let s = summarize(&c, &sel);
        assert_eq!((s.deleted_on_right, s.totals.new.files), (0, 1));
    }

    #[test]
    fn case_rename_is_a_zero_byte_change_and_blocked_items_are_skipped() {
        let c = compare(
            Mode::Mirror,
            tree(&[("A", 5, 100)]),
            tree(&[("a", 5, 100)]),
            None,
        );
        let s = summarize(&c, &Selection::default());
        assert_eq!(s.totals.changed, Count { files: 1, bytes: 0 });
        let c = compare(
            Mode::Mirror,
            blocked(tree(&[]), "d", crate::scan::BlockReason::Link),
            tree(&[("d/x", 1, 1)]),
            None,
        );
        let s = summarize(&c, &Selection::default());
        assert_eq!(
            s.skipped
                .iter()
                .map(|b| b.path.as_str())
                .collect::<Vec<_>>(),
            ["d"]
        );
        assert_eq!(s.totals.remove.files, 0);
    }

    #[test]
    fn skipped_lists_only_outermost_blocked_items() {
        use crate::scan::BlockReason;
        let left = blocked(
            blocked(
                tree(&[]),
                "a",
                BlockReason::Unreadable {
                    detail: "denied".into(),
                },
            ),
            "z",
            BlockReason::NameClash,
        );
        let c = compare(
            Mode::Mirror,
            left,
            tree(&[("a/1.txt", 1, 1), ("a/2.txt", 1, 1), ("z", 1, 1)]),
            None,
        );
        let s = summarize(&c, &Selection::default());
        let got: Vec<_> = s
            .skipped
            .iter()
            .map(|b| (b.path.as_str(), b.reason.clone()))
            .collect();
        assert_eq!(
            got,
            [
                (
                    "a",
                    BlockReason::Unreadable {
                        detail: "denied".into()
                    }
                ),
                ("z", BlockReason::NameClash)
            ]
        );
    }

    #[test]
    fn folder_rows_group_loose_files() {
        let c = compare(
            Mode::Mirror,
            tree(&[
                ("a/x", 1, 100),
                ("a/y", 2, 100),
                ("b/z", 3, 100),
                ("b/sub/w", 1, 100),
                ("top.txt", 4, 100),
                ("same/s", 1, 100),
            ]),
            tree(&[("same/s", 1, 100)]),
            None,
        );
        let rows = folder_rows(&c, &Selection::default(), &RelPath::root());
        assert_eq!(
            rows.iter()
                .map(|r| (
                    r.path.as_str(),
                    r.loose_files,
                    r.new,
                    r.transfer_bytes,
                    r.has_subfolders
                ))
                .collect::<Vec<_>>(),
            [
                ("a", false, 2, 3, false),
                ("b", false, 2, 4, true),
                ("same", false, 0, 0, false),
                ("", true, 1, 4, false)
            ]
        );
        let mut sel = Selection::default();
        sel.left_out.insert(key("b"));
        assert!(
            folder_rows(&c, &sel, &RelPath::new("b"))
                .iter()
                .all(|r| r.left_out)
        );
        sel.set_loose_files(&c, &RelPath::root(), false);
        assert!(sel.is_left_out(&key("top.txt")) && !sel.is_left_out(&key("a/x")));
        assert!(
            folder_rows(&c, &sel, &RelPath::root())
                .last()
                .unwrap()
                .left_out
        );
        sel.set_loose_files(&c, &RelPath::root(), true);
        assert!(!sel.is_left_out(&key("top.txt")));
        assert!(
            !folder_rows(&c, &sel, &RelPath::root())
                .last()
                .unwrap()
                .left_out
        );
    }

    #[test]
    fn rows_carry_their_key() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Photos/x", 1, 100), ("Top.txt", 1, 100)]),
            tree(&[]),
            None,
        );
        let rows = folder_rows(&c, &Selection::default(), &RelPath::root());
        assert_eq!(
            rows.iter()
                .map(|r| (r.path.as_str(), r.key.clone()))
                .collect::<Vec<_>>(),
            [("Photos", key("photos")), ("", key(""))]
        );
        let q = ItemQuery {
            categories: vec![],
            search: String::new(),
            offset: 0,
            limit: 10,
        };
        let (items, _) = query_items(&c, &Selection::default(), &q);
        assert_eq!(
            items
                .iter()
                .map(|r| (r.path.as_str(), r.key.clone()))
                .collect::<Vec<_>>(),
            [
                ("Photos", key("photos")),
                ("Photos/x", key("photos/x")),
                ("Top.txt", key("top.txt"))
            ]
        );
        // The interface sends a row's key back as it got it.
        let json = serde_json::to_value(&rows[0]).unwrap();
        assert_eq!(json["key"], "photos");
        let mut sel = Selection::default();
        sel.left_out
            .insert(serde_json::from_value(json["key"].clone()).unwrap());
        assert!(sel.is_left_out(&key("photos/x")));
        assert_eq!(serde_json::to_value(&items[2]).unwrap()["key"], "top.txt");
    }

    #[test]
    fn query_filters_searches_and_pages() {
        let names: Vec<(String, u64, i64)> = (0..10)
            .map(|i| (format!("f{i}"), 1, 100))
            .chain([("same".to_string(), 1, 100)])
            .collect();
        let c = compare(
            Mode::Mirror,
            tree_owned(&names),
            tree(&[("same", 1, 100)]),
            None,
        );
        let q = |categories: Vec<Category>, search: &str, offset, limit| {
            query_items(
                &c,
                &Selection::default(),
                &ItemQuery {
                    categories,
                    search: search.into(),
                    offset,
                    limit,
                },
            )
        };
        assert_eq!(q(vec![], "", 0, 100).1, 10);
        let (rows, total) = q(vec![Category::New], "F1", 0, 5);
        assert_eq!((rows.len(), total, rows[0].path.as_str()), (1, 1, "f1"));
        let (rows, total) = q(vec![], "", 5, 3);
        assert_eq!((rows[0].path.as_str(), rows.len(), total), ("f5", 3, 10));
        assert_eq!(q(vec![Category::Same], "", 0, 10).1, 1);
    }

    #[test]
    fn search_ignores_case_and_unicode_form() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Caf\u{e9}/Notes.TXT", 1, 100), ("Other/a.txt", 1, 100)]),
            tree(&[]),
            None,
        );
        let q = |search: &str| {
            let (rows, total) = query_items(
                &c,
                &Selection::default(),
                &ItemQuery {
                    categories: vec![],
                    search: search.into(),
                    offset: 0,
                    limit: 10,
                },
            );
            (rows, total)
        };
        // The folder "Caf\u{e9}" is an item too, so the NFD needle includes the file name.
        let (rows, total) = q("CAFE\u{301}/NOTES");
        assert_eq!(total, 1);
        assert_eq!(rows[0].path.as_str(), "Caf\u{e9}/Notes.TXT");
        assert_eq!(q("notes.txt").1, 1);
    }

    #[test]
    fn query_rows_say_whether_they_are_included() {
        let c = compare(
            Mode::Update,
            tree(&[("a", 1, 100), ("b", 1, 100)]),
            tree(&[]),
            Some(&state_of(&[("a", 1, 100)])),
        );
        let mut sel = Selection::default();
        sel.left_out.insert(key("b"));
        let q = ItemQuery {
            categories: vec![],
            search: String::new(),
            offset: 0,
            limit: 10,
        };
        let (rows, _) = query_items(&c, &sel, &q);
        let got: Vec<_> = rows
            .iter()
            .map(|r| (r.path.as_str(), r.category, r.included))
            .collect();
        assert_eq!(
            got,
            [
                ("a", Category::DeletedOnRight, false),
                ("b", Category::New, false)
            ]
        );
    }
}
