//! Folders a sync would remove, but that will still hold something.

use crate::compare::{Action, Comparison, Item, Note};
use crate::model::{Kind, Mode, PerSide, Side};
use crate::paths::Key;
use crate::selection::{Selection, present};
use std::collections::BTreeSet;

const SIDES: [Side; 2] = [Side::Left, Side::Right];

/// The folders whose removal could only fail, because something in them stays:
/// a left-out or skipped item, one that is copied to the other side, or a
/// name that is always left out. Such a removal is neither planned nor
/// counted. A folder that has to make way for a file is not one of them: its
/// removal is tried, and reported when it fails (ruling R9a).
///
/// Update only removes folders that moves empty (see [`crate::moves`]), so
/// there a folder without a move in it, such as an empty one, stays as well
/// when the folder around it does.
#[derive(Debug, Default)]
pub(crate) struct KeptFolders(PerSide<BTreeSet<Key>>);

/// A folder to remove that is still being walked.
struct Open<'a> {
    key: &'a Key,
    /// Something was found that stays in it.
    holds: bool,
    /// Something in it is moved away.
    emptied: bool,
}

impl KeptFolders {
    /// The kept folders when `sel` runs on the whole comparison.
    pub fn of(cmp: &Comparison, sel: &Selection) -> KeptFolders {
        KeptFolders::among(cmp, &cmp.items, |key, item| {
            sel.effective_action_at(key, item)
        })
    }

    /// The kept folders among `items`, a run of `cmp.items` in key order, so
    /// that a folder comes right before what it holds.
    pub fn among<'a>(
        cmp: &Comparison,
        items: impl IntoIterator<Item = (&'a Key, &'a Item)>,
        action_of: impl Fn(&Key, &Item) -> Action,
    ) -> KeptFolders {
        let mut kept = KeptFolders::default();
        let mut open = PerSide::<Vec<Open>>::default();
        // In Update: closed folders that go only if the one around them does.
        let mut follow: Vec<(Key, Side, Key)> = Vec::new();
        let update = cmp.mode == Mode::Update;
        for (key, item) in items {
            for side in SIDES {
                kept.close(side, open.get_mut(side), Some(key), &mut follow);
            }
            let is_dir = |side| present(item, side).is_some_and(|p| p.kind == Kind::Dir);
            if open.left.is_empty() && open.right.is_empty() && !SIDES.into_iter().any(is_dir) {
                continue;
            }
            let action = action_of(key, item);
            // A skipped item may be on either side, and present on neither.
            let blocked = matches!(item.note, Some(Note::Blocked(_)));
            for side in SIDES {
                let removed = action == Action::Remove(side) || action == Action::MoveAway(side);
                if removed && is_dir(side) {
                    let holds = cmp.holds_excluded.get(side).contains(key);
                    let emptied = !update;
                    open.get_mut(side).push(Open {
                        key,
                        holds,
                        emptied,
                    });
                } else if let Some(folder) = open.get_mut(side).last_mut() {
                    folder.holds |= !removed && (blocked || present(item, side).is_some());
                    folder.emptied |= action == Action::MoveAway(side);
                }
            }
        }
        for side in SIDES {
            kept.close(side, open.get_mut(side), None, &mut follow);
        }
        // An outer folder closes after what is in it.
        for (key, side, outer) in follow.into_iter().rev() {
            let kept = kept.0.get_mut(side);
            if kept.contains(&outer) {
                kept.insert(key);
            }
        }
        kept
    }

    /// Closes the folders that `next` is not in. One that is kept keeps the
    /// folder around it.
    fn close(
        &mut self,
        side: Side,
        open: &mut Vec<Open>,
        next: Option<&Key>,
        follow: &mut Vec<(Key, Side, Key)>,
    ) {
        while let Some(folder) =
            open.pop_if(|f| !next.is_some_and(|n| n.is_within(f.key)))
        {
            let outer = open.last_mut();
            if folder.holds {
                self.0.get_mut(side).insert(folder.key.clone());
            } else if !folder.emptied
                && let Some(outer) = &outer
            {
                follow.push((folder.key.clone(), side, outer.key.clone()));
            }
            if let Some(outer) = outer {
                outer.holds |= folder.holds;
                outer.emptied |= folder.emptied;
            }
        }
    }

    /// What is left of `action` for the item at `key`.
    pub fn apply(&self, key: &Key, action: Action) -> Action {
        match action {
            Action::Remove(side) if self.0.get(side).contains(key) => Action::Nothing,
            other => other,
        }
    }
}
