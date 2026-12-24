//! Totals, warnings, folder rows and the file-list query behind the Review screen.

use crate::compare::{Action, Comparison, Item, Note, Way};
use crate::kept::KeptFolders;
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
        // The file goes, and nothing is copied over it.
        Action::Replace(way) if file_makes_way(item, way) => Category::Remove,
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
    /// `count` files and `folders` folders. `first` names files, and then
    /// folders if there is room.
    Removes {
        side: Side,
        count: u64,
        folders: u64,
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
    /// Files to write into each side. Empty ones write no bytes.
    pub write_files: PerSide<u64>,
    /// Files to remove from each side.
    pub remove_files: PerSide<u64>,
    /// Folders to create on each side.
    pub new_folders: PerSide<u64>,
    /// Folders to remove from each side, empty by then.
    pub remove_folders: PerSide<u64>,
    /// Names that only change their case.
    pub rename_files: u64,
    pub rename_folders: u64,
    /// Whether the two folders differ, or may differ because something was
    /// skipped. Ignores what is left out.
    pub differs: bool,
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

/// Whether the target has a file where the source has a folder.
fn file_makes_way(item: &Item, way: Way) -> bool {
    is_file_on(item, way.target())
        && present(item, way.source()).is_some_and(|p| p.kind == Kind::Dir)
}

/// What the plan's ops for one item do.
#[derive(Default)]
struct Work {
    writes_file: PerSide<bool>,
    removes_file: PerSide<bool>,
    creates_folder: PerSide<bool>,
    removes_folder: PerSide<bool>,
}

/// Follows [`crate::plan::build_plan`] op for op.
fn work(item: &Item, action: Action) -> Work {
    let mut w = Work::default();
    match action {
        Action::Copy(way) | Action::Replace(way) => {
            let target = way.target();
            let before = present(item, target).map(|p| p.kind);
            match present(item, way.source()).map(|p| p.kind) {
                Some(Kind::File) => {
                    *w.writes_file.get_mut(target) = true;
                    *w.removes_folder.get_mut(target) = before == Some(Kind::Dir);
                }
                Some(Kind::Dir) => {
                    *w.creates_folder.get_mut(target) = before != Some(Kind::Dir);
                    *w.removes_file.get_mut(target) = before == Some(Kind::File);
                }
                None => {}
            }
        }
        Action::KeepBoth => w.writes_file = PerSide::new(true, true),
        Action::Remove(side) => {
            *w.removes_file.get_mut(side) = is_file_on(item, side);
            *w.removes_folder.get_mut(side) =
                present(item, side).is_some_and(|p| p.kind == Kind::Dir);
        }
        Action::Nothing | Action::RenameCase(_) => {}
    }
    w
}

/// Bytes an action moves or removes.
fn action_bytes(item: &Item, action: Action) -> u64 {
    match action {
        Action::Replace(w) if file_makes_way(item, w) => size_on(item, w.target()),
        Action::Copy(w) | Action::Replace(w) => source_size(item, w),
        Action::KeepBoth => size_on(item, Side::Left) + size_on(item, Side::Right),
        Action::Remove(side) => size_on(item, side),
        Action::Nothing | Action::RenameCase(_) => 0,
    }
}

pub fn summarize(cmp: &Comparison, sel: &Selection) -> Summary {
    let kept = KeptFolders::of(cmp, sel);
    let mut totals = Totals::default();
    let mut write_bytes = PerSide::<u64>::default();
    let mut write_files = PerSide::<u64>::default();
    let mut remove_files = PerSide::<u64>::default();
    let mut new_folders = PerSide::<u64>::default();
    let (mut rename_files, mut rename_folders) = (0, 0);
    let mut differs = false;
    let mut side_files = PerSide::<u64>::default();
    let (mut removes, mut remove_folders, mut newer, mut conflicts) = (
        PerSide::<Tally>::default(),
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
        let cat = category(item, sel);
        differs |= cat != Category::Same;
        for side in [Side::Left, Side::Right] {
            if is_file_on(item, side) {
                *side_files.get_mut(side) += 1;
            }
        }
        if sel.is_left_out(key) {
            continue;
        }
        let is_file = item_is_file(item);
        let action = kept.apply(key, sel.effective_action(item));
        let work = work(item, action);
        for side in [Side::Left, Side::Right] {
            if *work.removes_file.get(side) {
                *remove_files.get_mut(side) += 1;
                removes.get_mut(side).add(&item.path);
            }
            *write_files.get_mut(side) += u64::from(*work.writes_file.get(side));
            *new_folders.get_mut(side) += u64::from(*work.creates_folder.get(side));
            if *work.removes_folder.get(side) {
                remove_folders.get_mut(side).add(&item.path);
            }
        }
        if matches!(action, Action::RenameCase(_)) {
            rename_files += u64::from(is_file);
            rename_folders += u64::from(!is_file);
        }
        // The rest counts files.
        if !is_file {
            continue;
        }
        match action {
            Action::Copy(w) | Action::Replace(w) => {
                *write_bytes.get_mut(w.target()) += source_size(item, w);
            }
            Action::KeepBoth => {
                write_bytes.left += size_on(item, Side::Right);
                write_bytes.right += size_on(item, Side::Left);
            }
            Action::Remove(_) | Action::Nothing | Action::RenameCase(_) => {}
        }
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
        let files = std::mem::take(removes.get_mut(side));
        let folders = remove_folders.get(side);
        if files.count + folders.count > 0 {
            let mut first = files.first;
            first.extend(folders.first.iter().cloned());
            first.truncate(FIRST_FEW);
            warnings.push(Warning::Removes {
                side,
                count: files.count,
                folders: folders.count,
                first,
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
        write_files,
        remove_files,
        new_folders,
        remove_folders: PerSide::new(remove_folders.left.count, remove_folders.right.count),
        rename_files,
        rename_folders,
        differs,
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
    /// Unresolved conflicts only.
    pub conflicts: u64,
    /// Folders to create and to remove, this one included.
    pub new_folders: u64,
    pub remove_folders: u64,
    pub transfer_bytes: u64,
    pub has_subfolders: bool,
    pub left_out: bool,
    /// The row is not left out, but something in it is.
    pub partly_left_out: bool,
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
            new_folders: 0,
            remove_folders: 0,
            transfer_bytes: 0,
            has_subfolders: false,
            left_out: false,
            partly_left_out: false,
        }
    }

    /// Adds what `action` does with `item`.
    fn add(&mut self, item: &Item, sel: &Selection, action: Action) {
        let work = work(item, action);
        for side in [Side::Left, Side::Right] {
            self.new_folders += u64::from(*work.creates_folder.get(side));
            self.remove_folders += u64::from(*work.removes_folder.get(side));
        }
        if !item_is_file(item) {
            return;
        }
        let removes_file = work.removes_file.left || work.removes_file.right;
        match action {
            _ if removes_file => self.remove += 1,
            Action::Copy(_) => self.new += 1,
            Action::Replace(_) | Action::RenameCase(_) | Action::KeepBoth => self.changed += 1,
            Action::Remove(_) | Action::Nothing => {}
        }
        if !removes_file {
            self.transfer_bytes += action_bytes(item, action);
        }
        if matches!(item.note, Some(Note::Conflict(_))) && sel.resolution_for(item).is_none() {
            self.conflicts += 1;
        }
    }
}

/// The child folders of `parent` in key order, then one row for the files
/// directly inside `parent` (when there are any). A row counts what will sync.
/// One that is left out counts what would if it were put back, which keeps
/// anything left out inside it left out.
pub fn folder_rows(cmp: &Comparison, sel: &Selection, parent: &RelPath) -> Vec<FolderRow> {
    let parent_key = parent.key();
    let child_depth = parent.depth() + 1;
    let mut children: BTreeMap<Key, FolderRow> = BTreeMap::new();
    // All the files directly inside, and those that aren't left out one by one.
    let mut all_loose = FolderRow::new(parent.clone(), true);
    let mut kept_loose = all_loose.clone();
    let (mut loose_count, mut loose_left_out) = (0u64, 0u64);
    // The child folder that `item` belongs to (or is).
    let child_of = |item: &Item| {
        let parts: Vec<&str> = item.path.as_str().split('/').take(child_depth).collect();
        RelPath::new(&parts.join("/"))
    };
    let below = || subtree(cmp, &parent_key).filter(|(k, _)| **k != parent_key);
    // As if each row were put back, like the counts.
    let kept = KeptFolders::among(cmp, below(), |key, item| {
        if sel.is_left_out_below(&child_of(item).key(), key) {
            Action::Nothing
        } else {
            sel.chosen_action(item)
        }
    });

    for (key, item) in below() {
        let action = kept.apply(key, sel.chosen_action(item));
        let depth = item.path.depth();
        if depth == child_depth && item_is_file(item) {
            all_loose.add(item, sel, action);
            loose_count += 1;
            if sel.is_left_out_below(&parent_key, key) {
                loose_left_out += 1;
            } else {
                kept_loose.add(item, sel, action);
            }
            continue;
        }
        let child_path = child_of(item);
        let child_key = child_path.key();
        let row = children
            .entry(child_key.clone())
            .or_insert_with(|| FolderRow::new(child_path, false));
        if depth > child_depth {
            // A folder below the child, or any file deeper than the child's own files.
            row.has_subfolders |= !item_is_file(item) || depth > child_depth + 1;
        }
        if sel.is_left_out_below(&child_key, key) {
            row.partly_left_out = true;
        } else {
            row.add(item, sel, action);
        }
    }

    let mut rows: Vec<FolderRow> = children
        .into_iter()
        .map(|(key, mut row)| {
            row.left_out = sel.is_left_out(&key);
            row.partly_left_out &= !row.left_out;
            row
        })
        .collect();
    if loose_count > 0 {
        let all_out = loose_left_out == loose_count;
        let mut loose = if all_out { all_loose } else { kept_loose };
        loose.left_out = all_out || sel.is_left_out(&parent_key);
        loose.partly_left_out = !loose.left_out && loose_left_out > 0;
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
    let kept = KeptFolders::of(cmp, sel);
    let mut total = 0;
    let mut page = Vec::new();
    for (key, item) in &cmp.items {
        let action = sel.effective_action(item);
        let runs = kept.apply(key, action);
        let cat = if runs == action {
            category(item, sel)
        } else {
            Category::LeftAlone
        };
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
                action: runs,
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
                folders: 0,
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

    fn row(c: &Comparison, sel: &Selection, parent: &str, path: &str, loose: bool) -> FolderRow {
        folder_rows(c, sel, &RelPath::new(parent))
            .into_iter()
            .find(|r| r.path.as_str() == path && r.loose_files == loose)
            .unwrap()
    }

    #[test]
    fn a_row_counts_only_what_will_sync_and_says_when_part_is_left_out() {
        let c = compare(
            Mode::Mirror,
            tree(&[("a/x", 1, 100), ("a/sub/y", 20, 100), ("b/z", 3, 100)]),
            tree(&[]),
            None,
        );
        let mut sel = Selection::default();
        let a = row(&c, &sel, "", "a", false);
        assert_eq!((a.new, a.transfer_bytes, a.partly_left_out), (2, 21, false));

        sel.left_out.insert(key("a/sub"));
        let a = row(&c, &sel, "", "a", false);
        assert_eq!((a.new, a.transfer_bytes), (1, 1));
        assert!(a.partly_left_out && !a.left_out);
        assert!(!row(&c, &sel, "", "b", false).partly_left_out);

        // A row that is left out itself shows what it would sync.
        let sub = row(&c, &sel, "a", "a/sub", false);
        assert_eq!((sub.new, sub.transfer_bytes), (1, 20));
        assert!(sub.left_out && !sub.partly_left_out);
        sel.left_out.insert(key("a"));
        let a = row(&c, &sel, "", "a", false);
        assert_eq!((a.new, a.transfer_bytes), (1, 1));
        assert!(a.left_out && !a.partly_left_out);
        let sub = row(&c, &sel, "a", "a/sub", false);
        assert_eq!((sub.new, sub.left_out), (1, true));
    }

    #[test]
    fn a_folder_with_only_same_files_left_out_below_is_partly_left_out() {
        let spec = [("a/x", 1, 100), ("a/sub/y", 1, 100)];
        let c = compare(Mode::Mirror, tree(&spec), tree(&spec), None);
        let mut sel = Selection::default();
        sel.left_out.insert(key("a/sub"));
        assert!(row(&c, &sel, "", "a", false).partly_left_out);
    }

    #[test]
    fn the_loose_files_row_can_be_partly_left_out() {
        let c = compare(
            Mode::Mirror,
            tree(&[("one", 1, 100), ("two", 20, 100)]),
            tree(&[]),
            None,
        );
        let mut sel = Selection::default();
        sel.left_out.insert(key("one"));
        let r = row(&c, &sel, "", "", true);
        assert_eq!((r.new, r.transfer_bytes), (1, 20));
        assert!(r.partly_left_out && !r.left_out);
        sel.left_out.insert(key("two"));
        let r = row(&c, &sel, "", "", true);
        assert_eq!((r.new, r.transfer_bytes), (2, 21));
        assert!(!r.partly_left_out && r.left_out);
    }

    #[test]
    fn rows_count_opted_in_files_and_resolved_conflicts_by_what_they_do() {
        use crate::selection::Resolution;
        let c = compare(
            Mode::Update,
            tree(&[("a/x", 4, 100)]),
            tree(&[("a/", 0, 0)]),
            Some(&state_of(&[("a/x", 4, 100)])),
        );
        let mut sel = Selection::default();
        assert_eq!(row(&c, &sel, "", "a", false).new, 0);
        sel.opted_in.insert(key("a/x"));
        let a = row(&c, &sel, "", "a", false);
        assert_eq!((a.new, a.transfer_bytes), (1, 4));

        let c = compare(
            Mode::TwoWay,
            tree(&[("a/x", 4, 100), ("a/y", 1, 100)]),
            tree(&[("a/x", 6, 200), ("a/y", 2, 200)]),
            None,
        );
        let mut sel = Selection::default();
        let a = row(&c, &sel, "", "a", false);
        assert_eq!((a.changed, a.conflicts), (0, 2));
        sel.resolutions.insert(key("a/x"), Resolution::KeepRight);
        let a = row(&c, &sel, "", "a", false);
        assert_eq!((a.changed, a.conflicts, a.transfer_bytes), (1, 1, 6));
        sel.resolutions.insert(key("a/x"), Resolution::KeepBoth);
        let a = row(&c, &sel, "", "a", false);
        assert_eq!((a.changed, a.conflicts, a.transfer_bytes), (1, 1, 10));
    }

    #[test]
    fn rows_count_the_folders_to_create_and_remove() {
        let c = compare(
            Mode::Mirror,
            tree(&[("k", 1, 1), ("new/in/", 0, 0)]),
            tree(&[("k", 1, 1), ("old/", 0, 0)]),
            None,
        );
        let sel = Selection::default();
        assert_eq!(row(&c, &sel, "", "new", false).new_folders, 2);
        assert_eq!(row(&c, &sel, "", "old", false).remove_folders, 1);
    }

    /// The counts of `s` that describe work, taken from the plan's ops instead.
    fn assert_matches_plan(c: &Comparison, sel: &Selection) {
        use crate::plan::{OpKind, PlanOptions, build_plan};
        let opts = PlanOptions {
            labels: PerSide::new("L".into(), "R".into()),
        };
        let plan = build_plan(c, sel, &opts);
        let s = summarize(c, sel);
        let on = |side: Side, f: &dyn Fn(&OpKind) -> bool| {
            plan.ops
                .iter()
                .filter(|o| o.kind.target_side() == side && f(&o.kind))
                .count() as u64
        };
        for side in [Side::Left, Side::Right] {
            let dirs = |k: &OpKind| matches!(k, OpKind::CreateDir { .. });
            let copies = |k: &OpKind| matches!(k, OpKind::Copy { .. });
            let removed = |k: &OpKind| {
                matches!(
                    k,
                    OpKind::Remove {
                        kind: Kind::Dir,
                        ..
                    }
                )
            };
            assert_eq!(*s.new_folders.get(side), on(side, &dirs), "{plan:?}");
            assert_eq!(*s.write_files.get(side), on(side, &copies), "{plan:?}");
            assert_eq!(*s.remove_folders.get(side), on(side, &removed), "{plan:?}");
            let files = |k: &OpKind| {
                matches!(
                    k,
                    OpKind::Remove {
                        kind: Kind::File,
                        ..
                    }
                )
            };
            assert_eq!(*s.remove_files.get(side), on(side, &files), "{plan:?}");
        }
        let work = s.new_folders.left
            + s.new_folders.right
            + s.write_files.left
            + s.write_files.right
            + s.remove_files.left
            + s.remove_files.right
            + s.remove_folders.left
            + s.remove_folders.right
            + s.rename_files
            + s.rename_folders;
        assert_eq!(work == 0, plan.ops.is_empty(), "{plan:?}");
        assert!(s.differs || plan.ops.is_empty(), "{plan:?}");
    }

    #[test]
    fn the_counts_match_the_plan() {
        use crate::selection::Resolution;
        let l = tree(&[
            ("same/s", 1, 100),
            ("new/deep/", 0, 0),
            ("new/f", 0, 100),
            ("Case/File", 1, 100),
            ("Empty/", 0, 0),
            ("fd", 1, 100),
            ("df/", 0, 0),
            ("df2/x", 1, 100),
            ("both", 1, 100),
        ]);
        let r = tree(&[
            ("same/s", 1, 100),
            ("old/deep/", 0, 0),
            ("old/f", 1, 100),
            ("case/file", 1, 100),
            ("empty/", 0, 0),
            ("fd/x", 1, 100),
            ("df", 1, 100),
            ("df2", 1, 100),
            ("both", 2, 200),
        ]);
        let state = state_of(&[
            ("same/s", 1, 100),
            ("old/deep/", 0, 0),
            ("old/f", 1, 100),
            ("new/deep/", 0, 0),
        ]);
        for mode in [Mode::Mirror, Mode::Update, Mode::TwoWay] {
            for state in [None, Some(&state)] {
                let c = compare(mode, l.clone(), r.clone(), state);
                let mut sel = Selection::default();
                assert_matches_plan(&c, &sel);
                sel.opted_in.insert(key("new"));
                assert_matches_plan(&c, &sel);
                for res in [
                    Resolution::KeepLeft,
                    Resolution::KeepRight,
                    Resolution::KeepBoth,
                ] {
                    for k in c.items.keys() {
                        sel.resolutions.insert(k.clone(), res);
                    }
                    assert_matches_plan(&c, &sel);
                }
                for out in ["new/deep", "old", "df", "fd"] {
                    sel.left_out.insert(key(out));
                    assert_matches_plan(&c, &sel);
                }
                sel.left_out.insert(key(""));
                assert_matches_plan(&c, &sel);
                assert!(summarize(&c, &sel).differs);
            }
        }
    }

    #[test]
    fn a_file_replaced_by_a_folder_counts_as_removed() {
        let c = compare(
            Mode::Mirror,
            tree(&[("k", 1, 1), ("x/in", 5, 100)]),
            tree(&[("k", 1, 1), ("x", 7, 100)]),
            None,
        );
        let sel = Selection::default();
        let s = summarize(&c, &sel);
        assert_eq!(s.totals.remove, Count { files: 1, bytes: 7 });
        assert_eq!(s.totals.changed, Count::default());
        assert_eq!((s.remove_files.right, s.new_folders.right), (1, 1));
        assert_eq!(s.write_bytes.right, 5);
        assert_eq!(
            s.warnings,
            [Warning::Removes {
                side: Side::Right,
                count: 1,
                folders: 0,
                first: vec![RelPath::new("x")]
            }]
        );
        // The warning's Review lists it, and its row says so.
        assert_eq!(category(&c.items[&key("x")], &sel), Category::Remove);
        let loose = row(&c, &sel, "", "", true);
        assert_eq!((loose.remove, loose.changed), (1, 0));
        assert_eq!(loose.transfer_bytes, 0);
        // A folder replaced by a file is still a changed file.
        let c = compare(
            Mode::Mirror,
            tree(&[("x", 1, 1)]),
            tree(&[("x/", 0, 0)]),
            None,
        );
        assert_eq!(category(&c.items[&key("x")], &sel), Category::Changed);
    }

    #[test]
    fn a_folder_that_keeps_something_is_not_counted_as_removed() {
        use crate::scan::BlockReason;
        let l = [("k", 1, 1)];
        let r = [
            ("k", 1, 1),
            ("old/a", 1, 1),
            ("old/in/b", 1, 1),
            ("gone/", 0, 0),
        ];
        let c = compare(Mode::Mirror, tree(&l), tree(&r), None);
        let mut sel = Selection::default();
        sel.left_out.insert(key("old/in/b"));
        let s = summarize(&c, &sel);
        assert_eq!((s.remove_files.right, s.remove_folders.right), (1, 1));
        assert_matches_plan(&c, &sel);
        // The rows and the file list agree.
        assert_eq!(row(&c, &sel, "", "old", false).remove_folders, 0);
        assert_eq!(row(&c, &sel, "", "gone", false).remove_folders, 1);
        let q = ItemQuery {
            categories: vec![Category::Remove],
            search: String::new(),
            offset: 0,
            limit: 10,
        };
        let paths = |c: &Comparison, sel: &Selection| -> Vec<String> {
            let (rows, _) = query_items(c, sel, &q);
            rows.iter().map(|r| r.path.as_str().to_string()).collect()
        };
        assert_eq!(paths(&c, &sel), ["gone", "old/a", "old/in/b"]);
        // A row that is left out itself shows what it would do if put back.
        sel.left_out.insert(key("old"));
        assert_eq!(row(&c, &sel, "", "old", false).remove_folders, 0);
        sel.left_out = [key("gone")].into();
        assert_eq!(row(&c, &sel, "", "gone", false).remove_folders, 1);
        assert_eq!(row(&c, &sel, "", "old", false).remove_folders, 2);

        // A skipped item stays too.
        let right = blocked(tree(&r), "old/in/link", BlockReason::Link);
        let c = compare(Mode::Mirror, tree(&l), right, None);
        let sel = Selection::default();
        let s = summarize(&c, &sel);
        assert_eq!((s.remove_files.right, s.remove_folders.right), (2, 1));
        assert_matches_plan(&c, &sel);
    }

    #[test]
    fn two_way_keeps_a_folder_that_gained_a_file() {
        // "d" was removed on the left, but the right side has a new file in it.
        let c = compare(
            Mode::TwoWay,
            tree(&[("k", 1, 1)]),
            tree(&[("k", 1, 1), ("d/old", 1, 1), ("d/new", 1, 1)]),
            Some(&state_of(&[("k", 1, 1), ("d/old", 1, 1)])),
        );
        let sel = Selection::default();
        let s = summarize(&c, &sel);
        assert_eq!((s.remove_files.right, s.remove_folders.right), (1, 0));
        assert_eq!(s.write_files.left, 1);
        assert_matches_plan(&c, &sel);
    }

    #[test]
    fn folder_only_changes_are_counted_and_warned_about() {
        let c = compare(
            Mode::Mirror,
            tree(&[("k", 1, 1), ("new/", 0, 0)]),
            tree(&[("k", 1, 1), ("old/in/", 0, 0)]),
            None,
        );
        let s = summarize(&c, &Selection::default());
        assert_eq!((s.new_folders.right, s.remove_folders.right), (1, 2));
        assert_eq!(
            s.warnings,
            [Warning::Removes {
                side: Side::Right,
                count: 0,
                folders: 2,
                first: vec![RelPath::new("old"), RelPath::new("old/in")]
            }]
        );
    }

    #[test]
    fn a_removal_warning_names_files_before_folders() {
        let c = compare(
            Mode::Mirror,
            tree(&[("k", 1, 1)]),
            tree(&[("k", 1, 1), ("old/f", 1, 1), ("z", 1, 1)]),
            None,
        );
        assert_eq!(
            summarize(&c, &Selection::default()).warnings,
            [Warning::Removes {
                side: Side::Right,
                count: 2,
                folders: 1,
                first: vec![
                    RelPath::new("old/f"),
                    RelPath::new("z"),
                    RelPath::new("old")
                ]
            }]
        );
    }

    #[test]
    fn case_renames_are_counted_by_kind() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Dir/A", 1, 1)]),
            tree(&[("dir/a", 1, 1)]),
            None,
        );
        let s = summarize(&c, &Selection::default());
        assert_eq!((s.rename_files, s.rename_folders), (1, 1));
    }

    #[test]
    fn differs_is_false_only_when_everything_is_the_same() {
        let same = [("a/x", 1, 100)];
        let c = compare(Mode::Mirror, tree(&same), tree(&same), None);
        assert!(!summarize(&c, &Selection::default()).differs);
        // Newer on the right, and a skipped item: nothing will run.
        let c = compare(
            Mode::Update,
            tree(&[("a", 1, 100)]),
            tree(&[("a", 2, 200)]),
            None,
        );
        assert!(summarize(&c, &Selection::default()).differs);
        let c = compare(
            Mode::Mirror,
            blocked(tree(&same), "d", crate::scan::BlockReason::Link),
            tree(&same),
            None,
        );
        assert!(summarize(&c, &Selection::default()).differs);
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
