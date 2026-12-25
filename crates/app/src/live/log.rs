//! The log's rows: what ended, in that order, searched and filtered.

use super::{LiveRun, OpState, Run, count, lock, size_of};
use crate::views::{LogAction, LogFilter, LogPage, LogQuery, LogRowView, rel_display};
use filesync_engine::plan::Op;
use filesync_engine::{OpKind, Plan, RelPath};

/// The log entries one search found so far. The log only grows, so the same
/// search goes on where it stopped.
#[derive(Default)]
pub(super) struct Hits {
    search: String,
    filter: Option<LogFilter>,
    /// How many log entries were looked at.
    seen: usize,
    ops: Vec<u32>,
}

fn wanted(filter: LogFilter, state: OpState) -> bool {
    match filter {
        LogFilter::All => true,
        LogFilter::Problems => state == OpState::Skipped,
        LogFilter::NotDone => state == OpState::NotDone,
    }
}

/// `needle` is folded like a key.
fn matches(op: &Op, needle: &str) -> bool {
    let (key, path) = (op.key.as_str(), op.kind.path());
    needle.is_empty()
        || key.contains(needle)
        // A "Keep both" copy has another name than its item.
        || (path.as_str().len() != key.len() && path.key().as_str().contains(needle))
        || matches!(&op.kind, OpKind::Move { from, .. } if from.key().as_str().contains(needle))
}

impl LiveRun {
    /// A page of the entries `q` asks for.
    pub fn log(&self, q: &LogQuery) -> LogPage {
        let needle = fold(&q.search);
        if needle.is_empty() && q.filter == LogFilter::All {
            let run = self.lock();
            return run.log_page(&run.ended, q);
        }
        let mut hits = lock(&self.hits);
        if hits.search != needle || hits.filter != Some(q.filter) {
            *hits = Hits {
                search: needle,
                filter: Some(q.filter),
                ..Hits::default()
            };
        }
        let (plan, new) = {
            let run = self.lock();
            let new: Vec<u32> = run.ended[hits.seen..]
                .iter()
                .copied()
                .filter(|&id| wanted(q.filter, run.ops[id as usize].state))
                .collect();
            hits.seen = run.ended.len();
            (run.plan.clone(), new)
        };
        if let Some(plan) = plan {
            let found = search(&plan, &hits.search, new);
            hits.ops.extend(found);
        }
        self.lock().log_page(&hits.ops, q)
    }
}

fn search(plan: &Plan, needle: &str, mut ids: Vec<u32>) -> Vec<u32> {
    ids.retain(|&id| matches(&plan.ops[id as usize], needle));
    ids
}

/// As keys are folded, but with the slashes at the ends kept.
pub(crate) fn fold(search: &str) -> String {
    let slashed = search.replace('\\', "/");
    let core = RelPath::new(&slashed).key().as_str().to_string();
    if core.is_empty() {
        return core;
    }
    let start = if slashed.starts_with('/') { "/" } else { "" };
    let end = if slashed.ends_with('/') { "/" } else { "" };
    format!("{start}{core}{end}")
}

impl Run {
    fn log_page(&self, ops: &[u32], q: &LogQuery) -> LogPage {
        let limit = q.limit as usize;
        let offset = q
            .offset
            .map_or(ops.len().saturating_sub(limit), |n| n as usize);
        let rows = match &self.plan {
            None => Vec::new(),
            Some(plan) => ops
                .iter()
                .skip(offset)
                .take(limit)
                .map(|&id| {
                    let kind = &plan.ops[id as usize].kind;
                    let action = self.action(id as usize, kind);
                    LogRowView {
                        path: rel_display(kind.path()),
                        moved_from: match kind {
                            OpKind::Move { from, .. } if action == LogAction::Move => {
                                Some(rel_display(from))
                            }
                            _ => None,
                        },
                        action,
                        to: kind.target_side(),
                        size: size_of(kind),
                        result: self.result(id as usize),
                    }
                })
                .collect(),
        };
        LogPage {
            offset: count(offset),
            rows,
            total: count(ops.len()),
            problems: self.problems,
            not_done: self.not_done,
        }
    }
}
