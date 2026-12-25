//! The file list behind the Review screen: the items that match a filter and
//! a search, as a tree of folders that can be closed.

use crate::compare::{Action, Comparison, Item, Note, Way};
use crate::kept::KeptFolders;
use crate::model::{Kind, Meta};
use crate::paths::{Key, RelPath, fold};
use crate::selection::Selection;
use crate::summary::{Category, category};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeQuery {
    /// Empty means everything except `Same` and `MovedAway`.
    pub categories: Vec<Category>,
    /// Case-insensitive substring of the path.
    pub search: String,
    /// Whether folders are open, except those in `toggled`.
    pub open: bool,
    pub toggled: HashSet<Key>,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TreeRow {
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
    /// A folder above it is left out, which including the row can't undo.
    pub folder_left_out: bool,
    pub left: Option<Meta>,
    pub right: Option<Meta>,
    /// Folders above it.
    pub depth: usize,
    /// Where in the list the row of its folder is.
    pub parent: Option<usize>,
    /// For a folder that has matching items in it.
    pub folder: Option<FolderPart>,
    /// For a file that is moved, the path it has now on the side that moves it.
    pub moved_from: Option<RelPath>,
}

/// The matching items in a folder, at any depth and without the folder
/// itself. Counts what is included, or everything when nothing is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FolderPart {
    pub open: bool,
    /// Whether the folder itself matches, or is only there for what is in it.
    pub matches: bool,
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    /// The folder is included, but something in it is not.
    pub partly_left_out: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreePage {
    pub rows: Vec<TreeRow>,
    /// Rows in the whole list, with what is closed taken away.
    pub total: usize,
    /// Matching items, in closed folders too.
    pub found: usize,
}

/// An item that matches, with what will become of it.
pub(crate) struct Found<'a> {
    pub key: &'a Key,
    pub item: &'a Item,
    category: Category,
    action: Action,
}

/// What an item is and what will run for it, when folders that stay are
/// taken into account.
fn outcome(key: &Key, item: &Item, sel: &Selection, kept: &KeptFolders) -> (Category, Action) {
    let action = sel.effective_action_at(key, item);
    let runs = kept.apply(key, action);
    let cat = if runs == action {
        category(item, sel)
    } else {
        Category::LeftAlone
    };
    (cat, runs)
}

/// The matching items, in key order.
#[cfg(test)]
pub(crate) fn find_items<'a>(
    cmp: &'a Comparison,
    sel: &Selection,
    categories: &[Category],
    search: &str,
) -> Vec<Found<'a>> {
    find(cmp, sel, &KeptFolders::of(cmp, sel), categories, search)
}

fn find<'a>(
    cmp: &'a Comparison,
    sel: &Selection,
    kept: &KeptFolders,
    categories: &[Category],
    search: &str,
) -> Vec<Found<'a>> {
    let needle = fold(search);
    cmp.items
        .iter()
        .filter(|(key, _)| needle.is_empty() || key.as_str().contains(&needle))
        .filter_map(|(key, item)| {
            let (category, action) = outcome(key, item, sel, kept);
            let wanted = if categories.is_empty() {
                !matches!(category, Category::Same | Category::MovedAway)
            } else {
                categories.contains(&category)
            };
            wanted.then_some(Found {
                key,
                item,
                category,
                action,
            })
        })
        .collect()
}

fn included(key: &Key, category: Category, sel: &Selection) -> bool {
    !sel.is_left_out(key) && category != Category::DeletedOnRight
}

fn kind_of(item: &Item) -> Kind {
    item.left.or(item.right).map_or(Kind::Dir, |p| p.kind)
}

/// The size on the side the action takes the file from.
fn shown_size(f: &Found) -> u64 {
    let from_right = matches!(
        f.action,
        Action::Copy(Way::ToLeft) | Action::Replace(Way::ToLeft) | Action::Move(Way::ToLeft)
    );
    let from = if from_right {
        f.item.right
    } else {
        f.item.left.or(f.item.right)
    };
    from.map_or(0, |p| p.meta.size)
}

/// Whether `key` is `folder` or below it.
fn within(key: &Key, folder: &str) -> bool {
    key.as_str()
        .strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn folder_part(inside: &[Found], sel: &Selection) -> FolderPart {
    let (mut kept, mut out) = (FolderPart::default(), FolderPart::default());
    for f in inside {
        let part = if included(f.key, f.category, sel) {
            &mut kept
        } else {
            &mut out
        };
        match kind_of(f.item) {
            Kind::File => {
                part.files += 1;
                part.bytes += shown_size(f);
            }
            Kind::Dir => part.folders += 1,
        }
    }
    let none = |p: &FolderPart| p.files + p.folders == 0;
    FolderPart {
        partly_left_out: !none(&out),
        ..if none(&kept) { out } else { kept }
    }
}

fn row(
    cmp: &Comparison,
    f: &Found,
    sel: &Selection,
    depth: usize,
    parent: Option<usize>,
    folder: Option<FolderPart>,
) -> TreeRow {
    let included = included(f.key, f.category, sel);
    TreeRow {
        path: f.item.path.clone(),
        key: f.key.clone(),
        kind: kind_of(f.item),
        category: f.category,
        action: f.action,
        note: f.item.note.clone(),
        included,
        folder_left_out: f.key.ancestors().any(|k| sel.left_out.contains(&k)),
        left: f.item.left.map(|p| p.meta),
        right: f.item.right.map(|p| p.meta),
        depth,
        parent,
        folder: folder.map(|part| FolderPart {
            partly_left_out: part.partly_left_out && included,
            ..part
        }),
        moved_from: match f.action {
            Action::Move(way) => (f.item.moved.as_ref())
                .and_then(|k| cmp.items.get(&**k))
                .map(|old| old.spelling(way.target()).clone()),
            _ => None,
        },
    }
}

/// A part of the matching items that is still to be listed. The end is
/// exclusive.
enum Next {
    /// The items in one folder, `prefix` bytes into their keys.
    Inside {
        start: usize,
        end: usize,
        prefix: usize,
        depth: usize,
        parent: Option<usize>,
    },
    /// One row and, when it is an open folder, what is in it. `len` is how
    /// much of its items' keys is its own.
    Row {
        start: usize,
        end: usize,
        len: usize,
        depth: usize,
        parent: Option<usize>,
    },
}

/// One page of the matching items under their folders: in each folder the
/// folders first, and then the files.
pub fn query_tree(cmp: &Comparison, sel: &Selection, q: &TreeQuery) -> TreePage {
    let kept = KeptFolders::of(cmp, sel);
    let found = find(cmp, sel, &kept, &q.categories, &q.search);
    let toggled: HashSet<&str> = q.toggled.iter().map(Key::as_str).collect();
    let mut page = TreePage {
        rows: Vec::new(),
        total: 0,
        found: found.len(),
    };
    // A stack of its own: folders can be nested thousands deep.
    let mut todo = vec![Next::Inside {
        start: 0,
        end: found.len(),
        prefix: 0,
        depth: 0,
        parent: None,
    }];
    while let Some(next) = todo.pop() {
        let (start, end, len, depth, parent) = match next {
            Next::Inside {
                start,
                end,
                prefix,
                depth,
                parent,
            } => {
                let (mut folders, mut files) = (Vec::new(), Vec::new());
                let mut at = start;
                while at < end {
                    let key = found[at].key.as_str();
                    let len = key[prefix..].find('/').map_or(key.len(), |i| prefix + i);
                    let child = &key[..len];
                    let more = |f: &Found| within(f.key, child);
                    // Most rows are single files.
                    let stop = if found[at + 1..end].first().is_some_and(more) {
                        at + 1 + found[at + 1..end].partition_point(more)
                    } else {
                        at + 1
                    };
                    let file =
                        stop == at + 1 && len == key.len() && kind_of(found[at].item) == Kind::File;
                    if file { &mut files } else { &mut folders }.push(Next::Row {
                        start: at,
                        end: stop,
                        len,
                        depth,
                        parent,
                    });
                    at = stop;
                }
                // Taken from the end, so the first folder goes in last.
                todo.extend(files.into_iter().rev());
                todo.extend(folders.into_iter().rev());
                continue;
            }
            Next::Row {
                start,
                end,
                len,
                depth,
                parent,
            } => (start, end, len, depth, parent),
        };
        let index = page.total;
        page.total += 1;
        let first = &found[start];
        let own = &first.key.as_str()[..len];
        let matches = first.key.as_str().len() == len;
        let inside = start + usize::from(matches)..end;
        let open = q.open != toggled.contains(own);
        if index >= q.offset && page.rows.len() < q.limit {
            let folder = (!inside.is_empty()).then(|| FolderPart {
                open,
                matches,
                ..folder_part(&found[inside.clone()], sel)
            });
            page.rows.push(if matches {
                row(cmp, first, sel, depth, parent, folder)
            } else {
                let parts: Vec<&str> = first.item.path.as_str().split('/').collect();
                let path = RelPath::new(&parts[..=depth].join("/"));
                let key = path.key();
                // A scan lists every folder, so this is only to be safe.
                let unlisted = Item {
                    path,
                    alt: None,
                    left: None,
                    right: None,
                    action: Action::Nothing,
                    note: None,
                    moved: None,
                };
                let (key, item) = cmp.items.get_key_value(&key).unwrap_or((&key, &unlisted));
                let (category, action) = outcome(key, item, sel, &kept);
                let f = Found {
                    key,
                    item,
                    category,
                    action,
                };
                row(cmp, &f, sel, depth, parent, folder)
            });
        }
        if open && !inside.is_empty() {
            todo.push(Next::Inside {
                start: inside.start,
                end,
                prefix: len + 1,
                depth: depth + 1,
                parent: Some(index),
            });
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::compare;
    use crate::model::Mode;
    use crate::testutil::*;

    fn all() -> TreeQuery {
        TreeQuery {
            open: true,
            limit: 1000,
            ..TreeQuery::default()
        }
    }

    /// Each row as its path, indented, with what a folder holds.
    fn shown(page: &TreePage) -> Vec<String> {
        page.rows
            .iter()
            .map(|r| {
                let mark = match r.folder {
                    Some(f) if f.open => "- ",
                    Some(_) => "+ ",
                    None => "",
                };
                format!("{}{mark}{}", "  ".repeat(r.depth), r.path.name())
            })
            .collect()
    }

    fn sample() -> Comparison {
        compare(
            Mode::Mirror,
            tree(&[
                ("b.txt", 1, 100),
                ("a/z.txt", 2, 100),
                ("a/sub/deep.txt", 4, 100),
                ("a-b/x.txt", 8, 100),
                ("empty/", 0, 0),
                ("same/s", 16, 100),
            ]),
            tree(&[("same/s", 16, 100), ("a/", 0, 0)]),
            None,
        )
    }

    #[test]
    fn folders_come_first_and_hold_their_items() {
        let page = query_tree(&sample(), &Selection::default(), &all());
        assert_eq!(
            shown(&page),
            [
                "- a",
                "  - sub",
                "    deep.txt",
                "  z.txt",
                "- a-b",
                "  x.txt",
                "empty",
                "b.txt",
            ]
        );
        assert_eq!(page.total, 8);
        // "a" is on both sides, so it is only there for what is in it.
        assert_eq!(page.found, 7);
        let parents: Vec<_> = page.rows.iter().map(|r| r.parent).collect();
        assert_eq!(
            parents,
            [None, Some(0), Some(1), Some(0), None, Some(4), None, None]
        );
        let a = page.rows[0].folder.unwrap();
        assert_eq!((a.files, a.folders, a.bytes, a.matches), (2, 1, 6, false));
        let sub = page.rows[1].folder.unwrap();
        assert_eq!((sub.files, sub.folders, sub.bytes), (1, 0, 4));
        assert!(sub.matches && page.rows[1].category == Category::New);
    }

    #[test]
    fn a_closed_folder_hides_what_is_in_it() {
        let (c, sel) = (sample(), Selection::default());
        let page = query_tree(
            &c,
            &sel,
            &TreeQuery {
                toggled: [key("a")].into(),
                ..all()
            },
        );
        assert_eq!(shown(&page), ["+ a", "- a-b", "  x.txt", "empty", "b.txt"]);
        assert_eq!((page.total, page.found), (5, 7));
        assert_eq!(page.rows[0].folder.unwrap().bytes, 6);

        // All closed, but for one.
        let page = query_tree(
            &c,
            &sel,
            &TreeQuery {
                open: false,
                toggled: [key("a")].into(),
                ..all()
            },
        );
        assert_eq!(
            shown(&page),
            ["- a", "  + sub", "  z.txt", "+ a-b", "empty", "b.txt"]
        );
    }

    #[test]
    fn pages_cut_the_tree_anywhere() {
        let (c, sel) = (sample(), Selection::default());
        let whole = query_tree(&c, &sel, &all());
        for offset in 0..10 {
            for limit in 0..4 {
                let page = query_tree(
                    &c,
                    &sel,
                    &TreeQuery {
                        offset,
                        limit,
                        ..all()
                    },
                );
                let want: Vec<_> = whole.rows.iter().skip(offset).take(limit).collect();
                assert_eq!(page.rows.iter().collect::<Vec<_>>(), want);
                assert_eq!((page.total, page.found), (whole.total, whole.found));
            }
        }
    }

    #[test]
    fn a_folder_counts_what_is_included() {
        let c = sample();
        let mut sel = Selection::default();
        sel.left_out.insert(key("a/sub"));
        let page = query_tree(&c, &sel, &all());
        let a = &page.rows[0];
        let part = a.folder.unwrap();
        assert_eq!((part.files, part.folders, part.bytes), (1, 0, 2));
        assert!(a.included && part.partly_left_out);
        // Left out itself: what it would copy.
        let sub = &page.rows[1];
        let part = sub.folder.unwrap();
        assert_eq!((part.files, part.bytes), (1, 4));
        assert!(!sub.included && !sub.folder_left_out && !part.partly_left_out);
        let deep = &page.rows[2];
        assert!(!deep.included && deep.folder_left_out);

        sel.left_out.insert(key("a"));
        let page = query_tree(&c, &sel, &all());
        assert_eq!(page.rows[0].folder.unwrap().bytes, 6);
        assert!(page.rows[1].folder_left_out);
    }

    #[test]
    fn a_folder_whose_shown_items_are_all_out_is_not_whole() {
        let mut sel = Selection::default();
        sel.left_out.insert(key("a/sub/deep.txt"));
        let q = TreeQuery {
            search: "deep".into(),
            ..all()
        };
        let page = query_tree(&sample(), &sel, &q);
        let a = &page.rows[0];
        assert!(a.included && a.folder.unwrap().partly_left_out);
        // The size is still what it would copy.
        assert_eq!(a.folder.unwrap().bytes, 4);
    }

    #[test]
    fn a_file_replaced_by_a_folder_holds_what_comes_in_it() {
        let c = compare(
            Mode::Mirror,
            tree(&[("x/in", 5, 100)]),
            tree(&[("x", 9, 100)]),
            None,
        );
        let page = query_tree(&c, &Selection::default(), &all());
        assert_eq!(shown(&page), ["- x", "  in"]);
        let part = page.rows[0].folder.unwrap();
        assert_eq!((part.files, part.bytes, part.matches), (1, 5, true));
    }

    #[test]
    fn sizes_are_those_of_the_file_that_is_taken() {
        // The right one is copied to the left.
        let c = compare(
            Mode::TwoWay,
            tree(&[("d/f", 1, 100)]),
            tree(&[("d/f", 7, 200)]),
            Some(&state_of(&[("d/f", 1, 100)])),
        );
        let page = query_tree(&c, &Selection::default(), &all());
        assert_eq!(page.rows[1].action, Action::Replace(Way::ToLeft));
        assert_eq!(page.rows[0].folder.unwrap().bytes, 7);
    }

    #[test]
    fn filters_and_searches() {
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
        let q = |categories: Vec<Category>, search: &str| {
            let q = TreeQuery {
                categories,
                search: search.into(),
                ..all()
            };
            shown(&query_tree(&c, &Selection::default(), &q))
        };
        assert_eq!(q(vec![], "").len(), 10);
        assert_eq!(q(vec![Category::New], "F1"), ["f1"]);
        assert_eq!(q(vec![Category::Same], ""), ["same"]);
        assert_eq!(q(vec![Category::Remove], "").len(), 0);
    }

    #[test]
    fn a_match_brings_the_folders_above_it() {
        let q = TreeQuery {
            search: "deep".into(),
            ..all()
        };
        let page = query_tree(&sample(), &Selection::default(), &q);
        assert_eq!(shown(&page), ["- a", "  - sub", "    deep.txt"]);
        assert_eq!((page.total, page.found), (3, 1));
        // "sub" is new, but it doesn't match the search.
        assert!(!page.rows[1].folder.unwrap().matches);
    }

    #[test]
    fn search_ignores_case_and_unicode_form() {
        let c = compare(
            Mode::Mirror,
            tree(&[("Caf\u{e9}/Notes.TXT", 1, 100), ("Other/a.txt", 1, 100)]),
            tree(&[]),
            None,
        );
        let found = |search: &str| -> Vec<String> {
            find_items(&c, &Selection::default(), &[], search)
                .iter()
                .map(|f| f.item.path.as_str().to_string())
                .collect()
        };
        // The folder "Caf\u{e9}" is an item too, so the NFD needle includes the file name.
        assert_eq!(found("CAFE\u{301}/NOTES"), ["Caf\u{e9}/Notes.TXT"]);
        assert_eq!(found("notes.txt").len(), 1);
    }

    #[test]
    fn rows_say_whether_they_are_included() {
        let c = compare(
            Mode::Update,
            tree(&[("a", 1, 100), ("b", 1, 100)]),
            tree(&[]),
            Some(&state_of(&[("a", 1, 100)])),
        );
        let mut sel = Selection::default();
        sel.left_out.insert(key("b"));
        let page = query_tree(&c, &sel, &all());
        let got: Vec<_> = page
            .rows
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

    #[test]
    fn very_deep_folders_are_fine() {
        let path = "d/".repeat(800) + "f";
        let c = compare(Mode::Mirror, tree(&[(&path, 1, 100)]), tree(&[]), None);
        let page = query_tree(
            &c,
            &Selection::default(),
            &TreeQuery {
                offset: 800,
                ..all()
            },
        );
        assert_eq!((page.total, page.rows.len()), (801, 1));
        assert_eq!(page.rows[0].depth, 800);
    }
}
