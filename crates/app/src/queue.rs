//! Reviewed compares that run one after another.

use crate::session::Session;
use crate::views::{CountView, QueueView};
use filesync_engine::platform::overlaps;
use filesync_engine::summary::summarize;
use filesync_engine::{PerSide, Side, Summary, written_sides};

pub struct Queued {
    pub id: String,
    pub session: Session,
    /// See [`QueueView::outdated`].
    pub outdated: bool,
}

impl Queued {
    pub fn summary(&self) -> Summary {
        summarize(&self.session.compared.comparison, &self.session.selection)
    }

    pub fn view(&self) -> QueueView {
        let sum = self.summary();
        let view = |side| crate::views::side_view(self.session.compared.sides.get(side));
        QueueView {
            id: self.id.clone(),
            left: view(Side::Left),
            right: view(Side::Right),
            mode: self.session.compared.mode,
            options: self.session.options(),
            copy: CountView {
                files: sum.write_files.left + sum.write_files.right,
                bytes: sum.write_bytes.left + sum.write_bytes.right,
            },
            remove_files: sum.remove_files.left + sum.remove_files.right,
            moved: sum.totals.moved.files + sum.rename_files + sum.rename_folders,
            outdated: self.outdated,
        }
    }
}

/// Which folder of `new` is one that `other` changes, or is changed by `new`
/// and used by `other`: after the first of the two, what was reviewed for the
/// second no longer holds.
pub fn clash(new: &Session, other: &Session) -> Option<Side> {
    let changes = |s: &Session, side: Side| written_sides(s.compared.mode).contains(&side);
    [Side::Left, Side::Right].into_iter().find(|&side| {
        [Side::Left, Side::Right].into_iter().any(|theirs| {
            (changes(new, side) || changes(other, theirs))
                && overlaps(
                    &new.compared.sides.get(side).location,
                    &other.compared.sides.get(theirs).location,
                )
        })
    })
}

/// Whether a sync of `synced` changes a folder that `other` uses.
pub fn changes_for(synced: &Session, other: &Session) -> bool {
    written_sides(synced.compared.mode).iter().any(|&side| {
        let changed = &synced.compared.sides.get(side).location;
        [Side::Left, Side::Right]
            .into_iter()
            .any(|theirs| overlaps(changed, &other.compared.sides.get(theirs).location))
    })
}

/// How much `queue` still writes to the drive of each side of `new`.
pub fn taken(queue: &[Queued], new: &Session) -> PerSide<u64> {
    let on = |side: Side| {
        let drive = new.compared.sides.get(side).location.drive();
        queue
            .iter()
            .map(|q| {
                let need = q.summary().need_bytes(q.session.compared.keep_old);
                [Side::Left, Side::Right]
                    .into_iter()
                    .filter(|&s| q.session.compared.sides.get(s).location.drive() == drive)
                    .map(|s| *need.get(s))
                    .sum::<u64>()
            })
            .sum()
    };
    PerSide::new(on(Side::Left), on(Side::Right))
}
