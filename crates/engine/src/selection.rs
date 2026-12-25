//! What the user chose on the Review screen: folders left out, deleted-on-right
//! opt-ins and conflict resolutions. Turns an item into the action that will run.

use crate::compare::{Action, Comparison, ConflictKind, Item, Note, Way};
use crate::model::{Kind, Present, Side};
use crate::paths::{Key, RelPath};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Resolution {
    KeepLeft,
    KeepRight,
    KeepBoth,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Selection {
    /// Items (and everything under them) that are not synced.
    pub left_out: BTreeSet<Key>,
    /// Update-mode items deleted on the right that the user wants copied back.
    pub opted_in: BTreeSet<Key>,
    pub resolutions: BTreeMap<Key, Resolution>,
}

impl Selection {
    /// True when `key` or any ancestor is left out.
    pub fn is_left_out(&self, key: &Key) -> bool {
        Self::covers(&self.left_out, key)
    }

    /// True when `key` or any ancestor is opted in.
    pub fn is_opted_in(&self, key: &Key) -> bool {
        Self::covers(&self.opted_in, key)
    }

    fn covers(set: &BTreeSet<Key>, key: &Key) -> bool {
        // Asked for every item, and most often there are only a few.
        if set.len() <= 16 {
            return set.iter().any(|k| key.is_within(k));
        }
        set.contains(key) || key.ancestors().any(|a| set.contains(&a))
    }

    /// The resolution that applies to `item`. A kind mismatch can't be resolved.
    pub(crate) fn resolution_for(&self, item: &Item) -> Option<Resolution> {
        match &item.note {
            Some(Note::Conflict(kind)) if *kind != ConflictKind::KindMismatch => {
                self.resolutions.get(&item.path.key()).copied()
            }
            _ => None,
        }
    }

    /// True when `key`, or a folder that holds it, is left out one by one:
    /// `folder` itself and what is above it don't count.
    pub(crate) fn is_left_out_below(&self, folder: &Key, key: &Key) -> bool {
        !self.left_out.is_empty()
            && std::iter::once(key.clone())
                .chain(key.ancestors())
                .take_while(|k| k != folder)
                .any(|k| self.left_out.contains(&k))
    }

    /// The action that will run for `item` once the selection is applied.
    pub fn effective_action(&self, item: &Item) -> Action {
        self.effective_action_at(&item.path.key(), item)
    }

    /// The same for an item whose key is at hand; making one takes a while
    /// when there are a million.
    pub(crate) fn effective_action_at(&self, key: &Key, item: &Item) -> Action {
        if self.is_left_out(key) {
            Action::Nothing
        } else {
            self.chosen_action(item)
        }
    }

    /// The action for `item` when it is not left out.
    pub(crate) fn chosen_action(&self, item: &Item) -> Action {
        if item.note == Some(Note::DeletedOnRight) && self.is_opted_in(&item.path.key()) {
            return Action::Copy(Way::ToRight);
        }
        match self.resolution_for(item) {
            Some(Resolution::KeepLeft) => make_match(Side::Left, item),
            Some(Resolution::KeepRight) => make_match(Side::Right, item),
            Some(Resolution::KeepBoth) => {
                if is_file_on(item, Side::Left) && is_file_on(item, Side::Right) {
                    Action::KeepBoth
                } else {
                    Action::Nothing
                }
            }
            None if self.partner(item).is_none() => item.action,
            None => match item.action {
                Action::Copy(way) => Action::Move(way),
                _ if item.left.is_some() => Action::MoveAway(Side::Left),
                _ => Action::MoveAway(Side::Right),
            },
        }
    }

    /// The other half of `item`'s move, unless it is left out: then each half
    /// is a file of its own.
    pub(crate) fn partner<'a>(&self, item: &'a Item) -> Option<&'a Key> {
        item.moved.as_deref().filter(|k| !self.is_left_out(k))
    }

    /// Leave out (`included` false) or put back the files directly inside `parent`.
    pub fn set_loose_files(&mut self, cmp: &Comparison, parent: &RelPath, included: bool) {
        for key in loose_files(cmp, parent) {
            if included {
                self.left_out.remove(&key);
            } else {
                self.left_out.insert(key);
            }
        }
    }
}

/// Make the other side match `keep`.
fn make_match(keep: Side, item: &Item) -> Action {
    let way = match keep {
        Side::Left => Way::ToRight,
        Side::Right => Way::ToLeft,
    };
    match (present(item, keep), present(item, keep.other())) {
        (Some(_), Some(_)) => Action::Replace(way),
        (Some(_), None) => Action::Copy(way),
        (None, Some(_)) => Action::Remove(keep.other()),
        (None, None) => Action::Nothing,
    }
}

pub(crate) fn present(item: &Item, side: Side) -> Option<&Present> {
    match side {
        Side::Left => item.left.as_ref(),
        Side::Right => item.right.as_ref(),
    }
}

pub(crate) fn is_file_on(item: &Item, side: Side) -> bool {
    present(item, side).is_some_and(|p| p.kind == Kind::File)
}

/// A file on either side.
pub(crate) fn item_is_file(item: &Item) -> bool {
    is_file_on(item, Side::Left) || is_file_on(item, Side::Right)
}

/// The item at `key` and everything below it, in key order.
pub(crate) fn subtree<'a>(
    cmp: &'a Comparison,
    key: &'a Key,
) -> impl Iterator<Item = (&'a Key, &'a Item)> {
    cmp.items
        .range(key.clone()..)
        .take_while(|(k, _)| k.is_within(key))
}

/// Keys of the files directly inside `parent`.
pub(crate) fn loose_files(cmp: &Comparison, parent: &RelPath) -> Vec<Key> {
    let parent_key = parent.key();
    subtree(cmp, &parent_key)
        .filter(|(_, item)| {
            item_is_file(item) && item.path.parent().map(|p| p.key()) == Some(parent_key.clone())
        })
        .map(|(k, _)| k.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::compare;
    use crate::model::Mode;
    use crate::testutil::*;

    fn eff(c: &Comparison, r: Resolution) -> Action {
        let mut s = Selection::default();
        s.resolutions.insert(key("a"), r);
        s.effective_action(&c.items[&key("a")])
    }

    #[test]
    fn resolutions_choose_the_action() {
        let both = compare(
            Mode::TwoWay,
            tree(&[("a", 1, 100)]),
            tree(&[("a", 2, 200)]),
            None,
        );
        let gone = compare(
            Mode::TwoWay,
            tree(&[("a", 2, 200)]),
            tree(&[]),
            Some(&state_of(&[("a", 1, 100)])),
        );
        let kind = compare(
            Mode::TwoWay,
            tree(&[("a", 1, 100)]),
            tree(&[("a/", 0, 0)]),
            Some(&state_of(&[("a", 1, 100)])),
        );
        assert_eq!(
            eff(&both, Resolution::KeepLeft),
            Action::Replace(Way::ToRight)
        );
        assert_eq!(
            eff(&both, Resolution::KeepRight),
            Action::Replace(Way::ToLeft)
        );
        assert_eq!(eff(&both, Resolution::KeepBoth), Action::KeepBoth);
        assert_eq!(eff(&gone, Resolution::KeepLeft), Action::Copy(Way::ToRight));
        assert_eq!(
            eff(&gone, Resolution::KeepRight),
            Action::Remove(Side::Left)
        );
        assert_eq!(eff(&gone, Resolution::KeepBoth), Action::Nothing);
        assert_eq!(eff(&kind, Resolution::KeepLeft), Action::Nothing);
    }

    #[test]
    fn deleted_on_right_is_an_opt_in() {
        let c = compare(
            Mode::Update,
            tree(&[("a", 1, 100)]),
            tree(&[]),
            Some(&state_of(&[("a", 1, 100)])),
        );
        let item = &c.items[&key("a")];
        let mut sel = Selection::default();
        assert_eq!(sel.effective_action(item), Action::Nothing);
        sel.opted_in.insert(key("a"));
        assert_eq!(sel.effective_action(item), Action::Copy(Way::ToRight));
        sel.left_out.insert(key("a"));
        assert_eq!(sel.effective_action(item), Action::Nothing);
    }

    #[test]
    fn left_out_and_opt_in_cover_a_folders_contents() {
        let mut sel = Selection::default();
        sel.left_out.insert(key("A"));
        sel.opted_in.insert(key("b"));
        assert!(sel.is_left_out(&key("a/x/y")) && sel.is_left_out(&key("a")));
        assert!(!sel.is_left_out(&key("ab")) && !sel.is_left_out(&key("")));
        assert!(sel.is_opted_in(&key("b/c")) && !sel.is_opted_in(&key("a")));
    }

    #[test]
    fn a_selection_from_json_matches_whatever_the_spelling() {
        // A row path typed or sent back by the interface leaves out the
        // folder however it is spelled.
        let c = compare(
            Mode::Mirror,
            tree(&[("photos/x", 1, 100), ("b", 1, 100)]),
            tree(&[]),
            None,
        );
        let sel: Selection = serde_json::from_str(
            r#"{"leftOut":["Photos"],"optedIn":["B"],"resolutions":{"PHOTOS/X":"keepLeft"}}"#,
        )
        .unwrap();
        assert!(sel.is_left_out(&key("photos/x")) && sel.is_opted_in(&key("b")));
        assert!(sel.resolutions.contains_key(&key("photos/x")));
        assert_eq!(
            sel.effective_action(&c.items[&key("photos/x")]),
            Action::Nothing
        );
    }

    #[test]
    fn untouched_items_keep_their_compare_action() {
        let c = compare(Mode::Mirror, tree(&[("a", 1, 100)]), tree(&[]), None);
        assert_eq!(
            Selection::default().effective_action(&c.items[&key("a")]),
            Action::Copy(Way::ToRight)
        );
    }
}
