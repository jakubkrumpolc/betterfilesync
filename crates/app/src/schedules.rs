//! Transfers that run by themselves at set times, saved as `schedules.json`.
//! When they run is with the system; see [`crate::tasks`].

use crate::recent::{RecentStore, SideMemo, short_path};
use crate::settings::{load, was_damaged, write_atomic};
use crate::views::{
    RecentSideView, ScheduleView, ScheduledEnd, ScheduledRun, SettingsProblem, When, device_view,
    display_path,
};
use chrono::{DateTime, Datelike, Days, Local, NaiveDateTime, NaiveTime, TimeDelta, TimeZone};
use filesync_engine::{Mode, Platform};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: String,
    pub left: SideMemo,
    pub right: SideMemo,
    pub mode: Mode,
    pub check_copies: bool,
    /// As in Recent, but it stays when the pair leaves that.
    pub left_out: Vec<String>,
    pub when: When,
    pub on: bool,
    /// Since when it should have run. Kept in the file, so that one the app
    /// was closed over isn't lost without a word.
    #[serde(default)]
    pub due_ms: Option<i64>,
    pub last: Option<ScheduledRun>,
}

impl Schedule {
    /// The pair's id in Recent.
    pub fn pair_id(&self) -> String {
        RecentStore::pair_id(&self.left.location, &self.right.location)
    }

    fn view(&self, platform: &dyn Platform, now: DateTime<Local>) -> ScheduleView {
        let side = |m: &SideMemo| RecentSideView {
            device: device_view(&m.device),
            place: m.location.id(),
            path: platform.locate(&m.location).map(|p| display_path(&p)),
            short_path: short_path(&m.location),
        };
        let next = self
            .on
            .then(|| self.when.next_after(now.naive_local()))
            .flatten();
        ScheduleView {
            id: self.id.clone(),
            left: side(&self.left),
            right: side(&self.right),
            mode: self.mode,
            check_copies: self.check_copies,
            left_out: self.left_out.len() as u64,
            when: self.when.clone(),
            on: self.on,
            next_ms: next.and_then(local_ms),
            due: self.due_ms.is_some(),
            last: self.last.clone(),
        }
    }
}

/// The hour that a change to summer time skips counts as the one after.
fn local_ms(at: NaiveDateTime) -> Option<i64> {
    let ms =
        |at: &NaiveDateTime| Some(Local.from_local_datetime(at).earliest()?.timestamp_millis());
    ms(&at).or_else(|| ms(&(at + TimeDelta::hours(1))))
}

impl When {
    /// Without days twice, in order. `None` for a time that isn't one, and
    /// without any day.
    pub fn checked(mut self) -> Option<When> {
        self.days.sort_unstable();
        self.days.dedup();
        let good = !self.days.is_empty()
            && self.days.iter().all(|d| *d < 7)
            && self.hour < 24
            && self.minute < 60;
        good.then_some(self)
    }

    pub fn next_after(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        let time = NaiveTime::from_hms_opt(self.hour.into(), self.minute.into(), 0)?;
        (0..=7)
            .filter_map(|days| now.date().checked_add_days(Days::new(days)))
            .filter(|day| {
                let day = day.weekday().num_days_from_monday();
                self.days.iter().any(|d| u32::from(*d) == day)
            })
            .map(|day| day.and_time(time))
            .find(|at| *at > now)
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    schedules: Vec<Schedule>,
}

pub struct ScheduleStore {
    path: PathBuf,
    schedules: Vec<Schedule>,
    no_save: Option<String>,
    problem: Option<SettingsProblem>,
}

impl ScheduleStore {
    /// Reads `schedules.json`, as [`RecentStore::open`] does its file.
    pub fn open(data_dir: &Path) -> ScheduleStore {
        let path = data_dir.join("schedules.json");
        let loaded = load::<File>(&path);
        ScheduleStore {
            problem: loaded.problem.or(was_damaged(&path)),
            path,
            schedules: loaded.data.map(|f| f.schedules).unwrap_or_default(),
            no_save: loaded.no_save,
        }
    }

    /// Why schedules are missing, until the user has heard of it.
    pub fn problem(&self) -> Option<SettingsProblem> {
        self.problem
    }

    pub fn all(&self) -> &[Schedule] {
        &self.schedules
    }

    pub fn find(&self, id: &str) -> Option<&Schedule> {
        self.schedules.iter().find(|s| s.id == id)
    }

    /// What a schedule for the pair leaves out.
    pub fn left_out(&self, pair_id: &str) -> Option<&[String]> {
        let same = self.schedules.iter().find(|s| s.pair_id() == pair_id)?;
        Some(&same.left_out)
    }

    pub fn add(&mut self, schedule: Schedule) -> io::Result<()> {
        let mut schedules = self.schedules.clone();
        schedules.push(schedule);
        self.commit(schedules)
    }

    pub fn remove(&mut self, id: &str) -> io::Result<()> {
        let mut schedules = self.schedules.clone();
        schedules.retain(|s| s.id != id);
        self.commit(schedules)
    }

    /// Does nothing without one with this id.
    pub fn change(&mut self, id: &str, edit: impl FnOnce(&mut Schedule)) -> io::Result<()> {
        let mut schedules = self.schedules.clone();
        if let Some(schedule) = schedules.iter_mut().find(|s| s.id == id) {
            edit(schedule);
        }
        self.commit(schedules)
    }

    pub fn set_left_out(&mut self, pair_id: &str, keys: &[String]) -> io::Result<()> {
        let mut schedules = self.schedules.clone();
        for schedule in schedules.iter_mut().filter(|s| s.pair_id() == pair_id) {
            schedule.left_out = keys.to_vec();
        }
        self.commit(schedules)
    }

    /// Its time has come. See [`Schedule::due_ms`].
    pub fn due(&mut self, id: &str, now_ms: i64) -> io::Result<()> {
        self.change_anyway(id, |s| s.due_ms = s.due_ms.or(Some(now_ms)))
    }

    /// Keeps how it ended.
    pub fn ended(&mut self, id: &str, at_ms: i64, end: ScheduledEnd) -> io::Result<()> {
        let last = ScheduledRun {
            at_ms,
            // There is nothing to do about one that went well.
            seen: matches!(
                end,
                ScheduledEnd::Done { problems: 0, .. } | ScheduledEnd::NothingToDo { .. }
            ),
            end,
        };
        self.change_anyway(id, |s| {
            s.last = Some(last.clone());
            s.due_ms = None;
        })
    }

    /// A change that can't be saved is there until the app closes.
    fn change_anyway(&mut self, id: &str, edit: impl Fn(&mut Schedule)) -> io::Result<()> {
        let result = self.change(id, &edit);
        if result.is_err()
            && let Some(schedule) = self.schedules.iter_mut().find(|s| s.id == id)
        {
            edit(schedule);
        }
        result
    }

    pub fn seen(&mut self) -> io::Result<()> {
        let mut schedules = self.schedules.clone();
        for last in schedules.iter_mut().filter_map(|s| s.last.as_mut()) {
            last.seen = true;
        }
        self.commit(schedules)
    }

    /// The user knows that some are missing, and goes on without them.
    pub fn accept_problem(&mut self) -> io::Result<()> {
        match self.problem {
            Some(_) => self.write(self.schedules.clone()),
            None => Ok(()),
        }
    }

    pub fn views(&self, platform: &dyn Platform, now: DateTime<Local>) -> Vec<ScheduleView> {
        self.schedules
            .iter()
            .map(|s| s.view(platform, now))
            .collect()
    }

    /// Saves `schedules`, and only then replaces those in memory.
    fn commit(&mut self, schedules: Vec<Schedule>) -> io::Result<()> {
        if schedules == self.schedules {
            return Ok(());
        }
        self.write(schedules)
    }

    fn write(&mut self, schedules: Vec<Schedule>) -> io::Result<()> {
        if let Some(why) = &self.no_save {
            return Err(io::Error::other(why.clone()));
        }
        let file = File {
            version: 1,
            schedules,
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(io::Error::other)?;
        write_atomic(&self.path, &bytes)?;
        self.schedules = file.schedules;
        self.problem = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn when(days: &[u8], hour: u8, minute: u8) -> When {
        When {
            days: days.to_vec(),
            hour,
            minute,
        }
    }

    /// The 21st of December 2026 is a Monday.
    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    #[test]
    fn the_next_time_is_later_today_or_on_the_next_day_chosen() {
        let w = when(&[0, 4], 18, 30);
        assert_eq!(w.next_after(at(21, 9, 0)), Some(at(21, 18, 30)));
        assert_eq!(w.next_after(at(21, 18, 30)), Some(at(25, 18, 30)));
        assert_eq!(w.next_after(at(22, 9, 0)), Some(at(25, 18, 30)));
        let once_a_week = when(&[0], 18, 30);
        assert_eq!(once_a_week.next_after(at(21, 19, 0)), Some(at(28, 18, 30)));
        assert_eq!(when(&[], 18, 30).next_after(at(21, 19, 0)), None);
    }

    #[test]
    fn a_time_is_checked_and_put_in_order() {
        assert_eq!(when(&[4, 0, 4], 8, 0).checked(), Some(when(&[0, 4], 8, 0)));
        for bad in [
            when(&[], 8, 0),
            when(&[7], 8, 0),
            when(&[1], 24, 0),
            when(&[1], 8, 60),
        ] {
            assert_eq!(bad.checked(), None);
        }
    }
}
