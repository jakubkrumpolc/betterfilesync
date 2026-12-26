//! One finished compare and what the user chose on it.

use crate::estimate::Pace;
use crate::views::{CompareView, Sides, folder_row_view, review_view, side_view};
use crate::views::{FolderRowView, ReviewView, RowsUnder, SelectionResult, TransferOptions};
use filesync_engine::guards::check_guards;
use filesync_engine::summary::{folder_rows, summarize};
use filesync_engine::{Compared, Key, Kind, PerSide, RelPath, RunReport, Selection};
use std::sync::Arc;

pub struct Session {
    pub compared: Arc<Compared>,
    pub selection: Selection,
    /// Read every copy back and compare it with its original.
    pub check_copies: bool,
    /// The room on each side ([`Engine::room`](filesync_engine::Engine::room)),
    /// read once when the compare finished (ruling A3); `u64::MAX` when
    /// unknown.
    pub free: PerSide<u64>,
    /// The pair's Recent entry, where left-out folders are remembered.
    pub recent_id: String,
    pub last_report: Option<RunReport>,
    /// True while a sync of this compare runs: compare and every selection
    /// change are refused.
    pub syncing: bool,
    /// The user has agreed to what the guard rails ask about, for just this
    /// selection.
    pub confirmed: bool,
    /// They had agreed to it when it was in the queue, and have changed
    /// nothing since. That is enough to put it back, not to sync it.
    pub agreed: bool,
    /// The schedule this runs for; nobody is looking at it.
    pub schedule: Option<String>,
    /// What an estimate of the time goes by.
    pub pace: Option<Pace>,
    /// A speed test would give a pace, and Settings allows one.
    pub measure: bool,
}

impl Session {
    /// Totals, warnings and guard rails for the current selection, using the
    /// stored free space (no new space reads).
    pub fn review(&self) -> ReviewView {
        let cmp = &self.compared.comparison;
        let summary = summarize(cmp, &self.selection);
        let keep_old = self.compared.keep_old;
        let guards = check_guards(cmp, &summary, self.free, keep_old);
        let estimate = self
            .pace
            .as_ref()
            .and_then(|pace| pace.estimate(&summary, self.check_copies));
        review_view(&summary, &guards, &self.free, keep_old, estimate)
    }

    /// The compare screen as it is after the compare.
    pub fn view(&self) -> CompareView {
        let sides = &self.compared.sides;
        CompareView {
            mode: self.compared.mode,
            options: self.options(),
            sides: Sides {
                left: side_view(&sides.left),
                right: side_view(&sides.right),
            },
            review: self.review(),
            rows: self.rows(&RelPath::root()),
            settings_problem: None,
            recent_problem: None,
            measure: self.measure,
            opted_in_folders: self.opted_in_folders(),
        }
    }

    fn opted_in_folders(&self) -> Vec<String> {
        let items = &self.compared.comparison.items;
        let is_folder = |key: &&Key| {
            let left = items.get(*key).and_then(|i| i.left.as_ref());
            left.is_some_and(|there| there.kind == Kind::Dir)
        };
        let folders = self.selection.opted_in.iter().filter(is_folder);
        folders.map(|k| k.as_str().to_string()).collect()
    }

    pub fn options(&self) -> TransferOptions {
        TransferOptions {
            keep_old: self.compared.keep_old,
            check_copies: self.check_copies,
        }
    }

    /// The folder rows directly under `parent`.
    pub fn rows(&self, parent: &RelPath) -> Vec<FolderRowView> {
        folder_rows(&self.compared.comparison, &self.selection, parent)
            .iter()
            .map(folder_row_view)
            .collect()
    }

    /// The review, and the rows of the root and of each expanded folder.
    /// `expanded` pairs each folder as the interface sent it with its
    /// checked path. The root comes first, once, even when it is also in
    /// `expanded`.
    pub fn result(&self, expanded: &[(String, RelPath)]) -> SelectionResult {
        let root = RelPath::root();
        let rows = std::iter::once((String::new(), &root))
            .chain(
                expanded
                    .iter()
                    .filter(|(_, rel)| *rel != root)
                    .map(|(shown, rel)| (shown.clone(), rel)),
            )
            .map(|(parent, rel)| RowsUnder {
                parent,
                rows: self.rows(rel),
            })
            .collect();
        SelectionResult {
            review: self.review(),
            rows,
            recent_problem: None,
        }
    }

    /// The left-out keys as Recent stores them.
    pub fn left_out_keys(&self) -> Vec<String> {
        self.selection
            .left_out
            .iter()
            .map(|k| k.as_str().to_string())
            .collect()
    }
}
