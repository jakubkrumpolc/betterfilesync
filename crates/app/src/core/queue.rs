//! The queue: reviewed compares leave the session for it, and come back one
//! by one to be synced.

use super::{AppCore, lock};
use crate::queue::{Queued, changes_for, clash, taken};
use crate::session::Session;
use crate::views::{AppError, CompareView, GuardView, QueueOutcome, QueueView, guard_view};
use filesync_engine::guards::{Guard, check_guards};
use filesync_engine::summary::summarize;
use filesync_engine::{PerSide, Side};
use std::sync::Arc;

impl AppCore {
    /// Puts the session at the end of the queue; there is no session then.
    /// `confirmed` accepts what needs confirmation, as for a sync.
    pub fn queue_add(&self, confirmed: bool) -> Result<QueueOutcome, AppError> {
        self.stop_speed_test();
        let mut slot = lock(&self.session);
        let session = slot.as_ref().ok_or(AppError::NoSession)?;
        if session.syncing {
            return Err(AppError::Busy);
        }
        // Things have changed since it ran.
        if session.last_report.is_some() {
            return Err(AppError::NotApplicable);
        }
        let mut queue = lock(&self.queue);
        if let Some(side) = queue.iter().find_map(|q| clash(session, &q.session)) {
            return Ok(QueueOutcome::Clash { side });
        }
        let compared = &session.compared;
        let sum = summarize(&compared.comparison, &session.selection);
        let guards = check_guards(&compared.comparison, &sum, session.free, compared.keep_old);
        let views = |blocking: bool| -> Vec<GuardView> {
            guards
                .iter()
                .filter(|g: &&Guard| g.is_blocking() == blocking)
                .map(guard_view)
                .collect()
        };
        let blocking = views(true);
        if !blocking.is_empty() {
            return Ok(QueueOutcome::Blocked { guards: blocking });
        }
        let taken = taken(&queue, session);
        let need = sum.need_bytes(compared.keep_old);
        let total = |side: Side| need.get(side) + taken.get(side);
        let total = PerSide::new(total(Side::Left), total(Side::Right));
        for side in [Side::Left, Side::Right] {
            let (need_here, free) = (*need.get(side), *session.free.get(side));
            if need_here > 0 && *total.get(side) > free {
                let need = *total.get(side);
                return Ok(QueueOutcome::NoRoom { side, need, free });
            }
        }
        let to_confirm = views(false);
        if !(confirmed || session.agreed || to_confirm.is_empty()) {
            return Ok(QueueOutcome::NeedsConfirmation { guards: to_confirm });
        }
        let mut session = slot.take().expect("looked at above");
        session.confirmed = true;
        queue.push(Queued {
            id: format!("{:016x}", rand_id()),
            session,
            outdated: false,
        });
        Ok(QueueOutcome::Added {
            queue: queue.iter().map(Queued::view).collect(),
        })
    }

    pub fn queue(&self) -> Vec<QueueView> {
        lock(&self.queue).iter().map(Queued::view).collect()
    }

    pub fn queue_remove(&self, id: &str) -> Vec<QueueView> {
        let mut queue = lock(&self.queue);
        queue.retain(|q| q.id != id);
        queue.iter().map(Queued::view).collect()
    }

    /// Takes one out of the queue and makes it the session: to `run` it, or
    /// to look at it again. Then a sync asks again what was confirmed. An
    /// outdated one is only good for comparing anew.
    pub fn queue_take(&self, id: &str, run: bool) -> Result<CompareView, AppError> {
        self.stop_speed_test();
        let mut slot = lock(&self.session);
        if slot.as_ref().is_some_and(|s| s.syncing) {
            return Err(AppError::Busy);
        }
        let mut queue = lock(&self.queue);
        let at = queue.iter().position(|q| q.id == id && !q.outdated);
        let mut session = queue.remove(at.ok_or(AppError::NotApplicable)?).session;
        // A compare that is still going on must not replace it.
        self.cancel_compare();
        session.agreed = session.confirmed;
        session.confirmed &= run;
        session.measure = false;
        let view = session.view();
        *slot = Some(session);
        *lock(&self.live) = Arc::default();
        Ok(view)
    }

    /// Puts the session back at the front of the queue, as it didn't run.
    pub fn queue_put_back(&self) -> Result<Vec<QueueView>, AppError> {
        let mut slot = lock(&self.session);
        let session = slot.as_ref().ok_or(AppError::NoSession)?;
        if session.syncing {
            return Err(AppError::Busy);
        }
        // One that did run must not run again: things have changed since.
        if session.last_report.is_some() || !session.confirmed {
            return Err(AppError::NotApplicable);
        }
        let mut queue = lock(&self.queue);
        let session = slot.take().expect("looked at above");
        let id = format!("{:016x}", rand_id());
        let outdated = false;
        queue.insert(
            0,
            Queued {
                id,
                session,
                outdated,
            },
        );
        Ok(queue.iter().map(Queued::view).collect())
    }

    /// After a sync of `synced`, what was reviewed for those in the queue
    /// that use a folder it changed may no longer hold.
    pub(super) fn outdate_queue(&self, synced: &Session) {
        for queued in lock(&self.queue).iter_mut() {
            queued.outdated |= changes_for(synced, &queued.session);
        }
    }
}

/// A number that no other thing of this app has.
pub(super) fn rand_id() -> u64 {
    use std::hash::{BuildHasher, RandomState};
    RandomState::new().hash_one(std::time::Instant::now())
}
