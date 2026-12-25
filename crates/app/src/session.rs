//! One finished compare and what the user chose on it.

use crate::views::{FolderRowView, ReviewView, RowsUnder, SelectionResult, TransferOptions};
use crate::views::{folder_row_view, review_view};
use filesync_engine::guards::check_guards;
use filesync_engine::summary::{folder_rows, summarize};
use filesync_engine::{Compared, PerSide, RelPath, RunReport, Selection};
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
}

impl Session {
    /// Totals, warnings and guard rails for the current selection, using the
    /// stored free space (no new space reads).
    pub fn review(&self) -> ReviewView {
        let cmp = &self.compared.comparison;
        let summary = summarize(cmp, &self.selection);
        let keep_old = self.compared.keep_old;
        let guards = check_guards(cmp, &summary, self.free, keep_old);
        review_view(&summary, &guards, &self.free, keep_old)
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
