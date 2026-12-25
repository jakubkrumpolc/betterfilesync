//! How long a sync will take: from the last one between the same two drives,
//! or from a speed test.

use crate::history::{PastRun, PastSide};
use crate::views::EstimateView;
use filesync_engine::speed::Measured;
use filesync_engine::{Compared, Mode, PerSide, Side, Summary};

/// A past sync tells something only if it was at least this large…
const LEAST_BYTES: u64 = 100_000_000;
/// …and took this long.
const LEAST_SECONDS: f64 = 5.0;
/// Many small files take longer than a few large ones with as many bytes. So
/// the average sizes may differ by this much at most.
const SIMILAR: f64 = 4.0;
/// Less than this is done before anyone has read how long it takes.
const TEST_FROM_BYTES: u64 = 500_000_000;
const TEST_FROM_FILES: u64 = 1_000;

/// How fast one past sync was.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PastPace {
    bytes: u64,
    files: u64,
    seconds: f64,
}

impl PastPace {
    fn of(run: &PastRun) -> Option<PastPace> {
        let pace = PastPace {
            bytes: run.bytes_copied?,
            files: run.counts.copied + run.counts.replaced,
            seconds: run.seconds?,
        };
        let enough = pace.bytes >= LEAST_BYTES && pace.files > 0 && pace.seconds >= LEAST_SECONDS;
        enough.then_some(pace)
    }

    fn seconds_for(&self, bytes: u64, files: u64) -> Option<f64> {
        if bytes == 0 || files == 0 {
            return None;
        }
        let average = |bytes: u64, files: u64| bytes as f64 / files as f64;
        let ratio = average(bytes, files) / average(self.bytes, self.files);
        ((1.0 / SIMILAR..=SIMILAR).contains(&ratio))
            .then(|| self.seconds * bytes as f64 / self.bytes as f64)
    }
}

/// What an estimate goes by.
#[derive(Debug, Clone, PartialEq)]
pub enum Pace {
    Past(PastPace),
    Measured(Measured),
}

fn work(sum: &Summary) -> (u64, u64) {
    (
        sum.write_bytes.left + sum.write_bytes.right,
        sum.write_files.left + sum.write_files.right,
    )
}

impl Pace {
    /// `None` when there is nothing to copy, or something too different from
    /// what the pace is of.
    pub fn estimate(&self, sum: &Summary, check_copies: bool) -> Option<EstimateView> {
        let (bytes, files) = work(sum);
        if files == 0 {
            return None;
        }
        let (seconds, tested) = match self {
            Pace::Past(past) => (past.seconds_for(bytes, files)?, false),
            Pace::Measured(measured) => (measured.seconds(sum, check_copies)?, true),
        };
        Some(EstimateView { seconds, tested })
    }
}

/// The last past sync that tells how long `sum` takes: between the same
/// drives, the same way, and with the copies checked or not.
pub fn past_pace(
    runs: &[PastRun],
    c: &Compared,
    sum: &Summary,
    check_copies: bool,
) -> Option<PastPace> {
    let drives = PerSide::new(
        c.sides.left.location.drive(),
        c.sides.right.location.drive(),
    );
    let on_same_drives = |run: &PastRun| {
        [Side::Left, Side::Right]
            .into_iter()
            .all(|side| match run.sides.get(side) {
                PastSide::Known(memo) => memo.location.drive() == *drives.get(side),
                PastSide::PathOnly { .. } => false,
            })
    };
    let (bytes, files) = work(sum);
    runs.iter()
        .filter(|r| (r.mode == Mode::TwoWay) == (c.mode == Mode::TwoWay))
        .filter(|r| (r.checked > 0) == check_copies)
        .filter(|r| on_same_drives(r))
        .filter_map(PastPace::of)
        .find(|pace| pace.seconds_for(bytes, files).is_some())
}

/// Whether the sync is large enough for a speed test.
pub fn worth_testing(sum: &Summary) -> bool {
    let (bytes, files) = work(sum);
    bytes >= TEST_FROM_BYTES || files >= TEST_FROM_FILES
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAST: PastPace = PastPace {
        bytes: 1_000_000_000,
        files: 100,
        seconds: 10.0,
    };

    #[test]
    fn similar_files_take_as_long_per_byte() {
        assert_eq!(PAST.seconds_for(3_000_000_000, 300), Some(30.0));
        assert_eq!(PAST.seconds_for(500_000_000, 200), Some(5.0));
    }

    #[test]
    fn files_of_another_size_tell_nothing() {
        assert_eq!(PAST.seconds_for(1_000_000_000, 401), None);
        assert_eq!(PAST.seconds_for(1_000_000_000, 24), None);
        assert_eq!(PAST.seconds_for(0, 24), None);
        assert_eq!(PAST.seconds_for(24, 0), None);
    }
}
