//! Folders a sync would remove, but that will still hold something.

use crate::compare::{Action, Comparison, Item, Note};
use crate::model::{Kind, PerSide, Side};
use crate::paths::Key;
use crate::selection::{Selection, present};
use std::collections::BTreeSet;

const SIDES: [Side; 2] = [Side::Left, Side::Right];

/// The folders whose removal could only fail, because something in them stays:
/// a left-out or skipped item, one that is copied to the other side, or a
/// name that is always left out. Such a removal is neither planned nor
/// counted. A folder that has to make way for a file is not one of them: its
/// removal is tried, and reported when it fails (ruling R9a).
#[derive(Debug, Default)]
pub(crate) struct KeptFolders(PerSide<BTreeSet<Key>>);

/// Folders to remove that are still being walked, outermost first, and
/// whether something was found that stays in them.
type Open<'a> = Vec<(&'a Key, bool)>;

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
        let mut open = PerSide::<Open>::default();
        for (key, item) in items {
            for side in SIDES {
                kept.close(side, open.get_mut(side), Some(key));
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
                    open.get_mut(side).push((key, holds));
                } else if !removed
                    && (blocked || present(item, side).is_some())
                    && let Some((_, holds)) = open.get_mut(side).last_mut()
                {
                    *holds = true;
                }
            }
        }
        for side in SIDES {
            kept.close(side, open.get_mut(side), None);
        }
        kept
    }

    /// Closes the folders that `next` is not in. One that is kept keeps the
    /// folder around it.
    fn close(&mut self, side: Side, open: &mut Open, next: Option<&Key>) {
        while let Some(&(key, holds)) = open.last()
            && !next.is_some_and(|n| n.is_within(key))
        {
            open.pop();
            if holds {
                self.0.get_mut(side).insert(key.clone());
                if let Some((_, outer)) = open.last_mut() {
                    *outer = true;
                }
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
